//! The commands the server runs for an agent (OpenSpec change
//! `agents-client-terminals`, design decisions 4 to 8): ACP's terminal
//! methods, answered from what the session keeps of each terminal.
//!
//! - **Offered or not.** The core's shell sets [`Offer`] at a spawn and a
//!   restart ([`AgentSession::offer_terminals`]); `initialize` advertises
//!   `terminal` only when it is on, and a terminal request to a session that
//!   didn't offer them is answered `-32601`, as before.
//! - **The reducer decides, the shell runs.** A `terminal/create` that
//!   passes the bounds gets an id (`brindle-1`, `brindle-2`, … for the
//!   session's life) and a [`TerminalOp::Start`] with the program, its
//!   arguments, its whole environment and its directory; it is answered
//!   once the core says the command started ([`CommandEvent::Started`]).
//!   `terminal/kill` and `terminal/release` of a running command, and the
//!   end of the agent's process, are [`TerminalOp::End`].
//! - **Output, once.** A command's bytes go through the plain-text filter
//!   once: into the [`Readback`] `terminal/output` reads, and into its tool
//!   row's `Output` item while a tool call names the terminal (the row is
//!   seeded with what was kept when it first does).
//! - **Lifetime is the agent process** (decision 5): every path that closes
//!   the process (`close_process`) ends its commands; a core restart ends
//!   them too ([`Input::TerminalsLost`](super::Input::TerminalsLost)).
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use std::collections::BTreeMap;

use brindle_remote_protocol::serde_json::{self, Value};
use brindle_transcript::{
    Event, Exit, ITEM_LIMIT, NoticeLevel, Output as ToolOutputItem, ToolItem, chunks, clean,
};

use crate::acp::envelope::Id;
use crate::acp::forms::{
    CommandExit, CreateTerminal, Refusal, Request, TerminalMethod, TerminalRefusal, TerminalRequest,
};
use crate::acp::limits::{
    MAX_TERMINAL_ENV, MAX_TERMINAL_REQUESTS, MAX_TERMINALS, TERMINAL_OUTPUT_LIMIT,
};
use crate::acp::plain;

use super::text::{bound, path_text};
use super::{AgentSession, Moment, Step};

/// The columns and rows of the PTY a command runs in (decision 4): wide
/// enough that a program that formats to its terminal's width rarely wraps.
pub const COMMAND_COLS: u16 = 160;
pub const COMMAND_ROWS: u16 = 50;

/// The variables a command gets unless the agent's environment or the
/// request sets them: a terminal with no capabilities and no pager, since
/// nobody types into it.
const COMMAND_DEFAULTS: [(&str, &str); 3] =
    [("TERM", "dumb"), ("PAGER", "cat"), ("GIT_PAGER", "cat")];

/// What a terminal request's answer says when the session's commands
/// ended with the agent's handling (`fail`): the agent runs on, so its
/// waiting requests are answered.
const HANDLING_FAILED: &str = "the terminal server's ACP handling failed";

/// Whether the session offers its agent the terminal methods, and the
/// environment the agent was started with, which its commands start from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Offer {
    #[default]
    Off,
    On {
        env: BTreeMap<String, String>,
    },
}

/// A session's terminals: the offer, the next id and the live terminals by
/// id (created and not released, nor ended with the agent's process).
#[derive(Debug, Clone, Default)]
pub struct Terminals {
    pub(in crate::acp) offer: Offer,
    /// The number the next terminal's id takes; ids are never reused in a
    /// session.
    pub(in crate::acp) next: u64,
    pub(in crate::acp) live: BTreeMap<String, Terminal>,
}

/// Equal when what a checkpoint keeps is (decision 10): the offer, the
/// next id, and each live terminal's id with the requests waiting on it.
/// Its output and its state are the running core's alone, so a restored
/// session equals the live one it came from.
impl PartialEq for Terminals {
    fn eq(&self, other: &Self) -> bool {
        let kept = |terminals: &Self| -> Vec<(String, Vec<Id>)> {
            terminals
                .live
                .iter()
                .map(|(id, terminal)| (id.clone(), terminal.waiting()))
                .collect()
        };
        self.offer == other.offer && self.next == other.next && kept(self) == kept(other)
    }
}

/// One terminal the agent created.
#[derive(Debug, Clone)]
pub struct Terminal {
    /// Its command line, for its tool row.
    pub(in crate::acp) command: String,
    /// The directory it runs in, for its tool row.
    pub(in crate::acp) cwd: String,
    pub(in crate::acp) state: TerminalState,
    pub(in crate::acp) text: Readback,
    /// The agent's `terminal/wait_for_exit` requests, answered at its exit.
    pub(in crate::acp) waits: Vec<Id>,
}

impl Terminal {
    /// A terminal as a checkpoint restores it: its waiting requests, to be
    /// answered once ([`Input::TerminalsLost`](super::Input::TerminalsLost)).
    pub(in crate::acp) fn restored(create: Option<Id>, waits: Vec<Id>) -> Self {
        Self {
            command: String::new(),
            cwd: String::new(),
            state: match create {
                Some(create) => TerminalState::Starting { create },
                None => TerminalState::Running,
            },
            text: Readback::new(0),
            waits,
        }
    }

    /// The create still waiting for its command to start, if any.
    pub(in crate::acp) fn create(&self) -> Option<&Id> {
        match &self.state {
            TerminalState::Starting { create } => Some(create),
            TerminalState::Running | TerminalState::Exited(_) => None,
        }
    }

    /// Every request of the agent's waiting on this terminal: its create,
    /// then its waits.
    pub(in crate::acp) fn waiting(&self) -> Vec<Id> {
        self.create()
            .into_iter()
            .cloned()
            .chain(self.waits.iter().cloned())
            .collect()
    }

    fn exit(&self) -> Option<CommandExit> {
        match self.state {
            TerminalState::Exited(exit) => Some(exit),
            TerminalState::Starting { .. } | TerminalState::Running => None,
        }
    }
}

/// Where a terminal's command is.
#[derive(Debug, Clone)]
pub enum TerminalState {
    /// Asked of the core; its create waits for the start.
    Starting {
        create: Id,
    },
    Running,
    Exited(CommandExit),
}

/// What a command the server runs for an agent did, as the core's shell
/// tells the reducer (holder events of the command's session).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandEvent<'a> {
    /// The holder started it.
    Started,
    /// It couldn't start: the holder's reason, or the core's.
    Failed {
        message: &'a str,
    },
    Output {
        bytes: &'a [u8],
    },
    /// It exited: its code, or none (a signal).
    Exited {
        code: Option<i32>,
    },
    /// Its holder ended under it.
    Lost,
}

/// What the core's shell does for a session's commands, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalOp {
    /// Runs a command for terminal `terminal`, in a PTY of
    /// [`COMMAND_COLS`] by [`COMMAND_ROWS`] on the agent's holder.
    Start {
        terminal: String,
        command: String,
        args: Vec<String>,
        /// The whole environment over the holder's: the defaults, the
        /// agent's, then the request's.
        env: BTreeMap<String, String>,
        cwd: String,
    },
    /// Hangs up terminal `terminal`'s command, or forgets one not yet
    /// started.
    End { terminal: String },
}

/// What a terminal keeps of its output for the agent to read back: the
/// last `limit` bytes of plain text, cut at a character boundary, and how
/// many were dropped before them.
#[derive(Debug, Clone, Default)]
pub struct Readback {
    filter: plain::State,
    buf: String,
    /// A character boundary of `buf`: the kept text starts here.
    start: usize,
    limit: usize,
    dropped: u64,
}

impl Readback {
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            ..Self::default()
        }
    }

    /// The kept text.
    pub fn text(&self) -> &str {
        self.buf.get(self.start..).unwrap_or_default()
    }

    /// Whether the front of the output was dropped.
    pub fn truncated(&self) -> bool {
        self.dropped > 0
    }

    /// Its kept text's last `limit` bytes at most, and how many bytes of
    /// the output came before them.
    fn tail(&self, limit: usize) -> (&str, u64) {
        let text = self.text();
        let mut from = text.len().saturating_sub(limit);
        while !text.is_char_boundary(from) {
            from += 1;
        }
        (&text[from..], self.dropped + from as u64)
    }

    /// Feeds the command's bytes, returning their plain text.
    fn feed(&mut self, bytes: &[u8]) -> String {
        let text = plain::feed(&mut self.filter, bytes);
        self.push(&text);
        text
    }

    /// Ends the output, returning the filter's last text.
    fn finish(&mut self) -> String {
        let text = plain::finish(&mut self.filter);
        self.push(&text);
        text
    }

    /// Appends `text`, keeping the last `limit` bytes; the buffer is
    /// compacted once the dropped part passes the limit, so a long output
    /// costs its length, not its length times the limit.
    fn push(&mut self, text: &str) {
        self.buf.push_str(text);
        let kept = self.buf.len() - self.start;
        if kept > self.limit {
            let mut start = self.buf.len() - self.limit;
            while !self.buf.is_char_boundary(start) {
                start += 1;
            }
            self.dropped += (start - self.start) as u64;
            self.start = start;
        }
        if self.start > self.limit.max(4096) {
            self.buf.drain(..self.start);
            self.start = 0;
        }
    }
}

impl AgentSession {
    /// Offers the agent the terminal methods, its commands starting from
    /// `env`, the environment it is spawned with; `None` offers none. An
    /// environment past [`MAX_TERMINAL_ENV`], as JSON, isn't kept, and no
    /// terminals are offered: returns whether they are.
    pub fn offer_terminals(&mut self, env: Option<&BTreeMap<String, String>>) -> bool {
        self.terminals.offer = match env {
            Some(env) if env_len(env) <= MAX_TERMINAL_ENV => Offer::On { env: env.clone() },
            Some(_) | None => Offer::Off,
        };
        self.offers_terminals()
    }

    /// Whether the agent is offered the terminal methods.
    pub fn offers_terminals(&self) -> bool {
        match self.terminals.offer {
            Offer::Off => false,
            Offer::On { .. } => true,
        }
    }
}

/// An environment's length as the checkpoint writes it.
pub(in crate::acp) fn env_len(env: &BTreeMap<String, String>) -> usize {
    serde_json::to_vec(env).map_or(usize::MAX, |json| json.len())
}

/// Whether `path` is absolute on either platform an agent runs on: a
/// POSIX path, a Windows drive path or a UNC path.
fn absolute(path: &str) -> bool {
    let bytes = path.as_bytes();
    let drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    path.starts_with('/') || path.starts_with("\\\\") || drive
}

/// A command line for a tool row: the program and its arguments, those
/// with a space or a quote quoted.
fn command_line(command: &str, args: &[String]) -> String {
    let mut line = command.to_owned();
    for arg in args {
        line.push(' ');
        if arg.is_empty() || arg.contains([' ', '\t', '"', '\'']) {
            line.push('\'');
            line.push_str(&arg.replace('\'', r"'\''"));
            line.push('\'');
        } else {
            line.push_str(arg);
        }
    }
    line
}

impl Step<'_> {
    /// A terminal request from the agent.
    pub(super) fn terminal_request(&mut self, id: Id, method: TerminalMethod, params: Value) {
        let env = match &self.s.terminals.offer {
            Offer::On { env } => env.clone(),
            Offer::Off => {
                let line = self.s.rpc.dialect().encode(Request::Error {
                    id: Some(&id),
                    refusal: Refusal::MethodNotFound,
                });
                self.out.stdin.extend(line);
                return self.mark(Moment::Answered);
            }
        };
        match self.s.rpc.dialect().terminal_request(method, params) {
            Ok(TerminalRequest::Create(create)) => self.create_terminal(id, create, env),
            Ok(TerminalRequest::Output { terminal }) => self.terminal_output(&id, &terminal),
            Ok(TerminalRequest::Wait { terminal }) => self.wait_for_terminal(id, &terminal),
            Ok(TerminalRequest::Kill { terminal }) => self.kill_terminal(&id, &terminal),
            Ok(TerminalRequest::Release { terminal }) => self.release_terminal(&id, &terminal),
            Err(bad) => self.refuse_terminal(&id, TerminalRefusal::BadParams(&bad.0)),
        }
    }

    fn create_terminal(
        &mut self,
        id: Id,
        create: CreateTerminal,
        agent_env: BTreeMap<String, String>,
    ) {
        let CreateTerminal {
            command,
            args,
            env,
            cwd,
            limit,
        } = create;
        if command.is_empty() {
            return self.refuse_terminal(&id, TerminalRefusal::BadParams("no command"));
        }
        let cwd = match cwd {
            Some(cwd) if !absolute(&cwd) => {
                return self.refuse_terminal(
                    &id,
                    TerminalRefusal::BadParams("cwd must be an absolute path"),
                );
            }
            Some(cwd) => cwd,
            None => self.s.cwd.clone(),
        };
        let asked = command.len()
            + cwd.len()
            + args.iter().map(String::len).sum::<usize>()
            + env
                .iter()
                .map(|(name, value)| name.len() + value.len())
                .sum::<usize>();
        if asked > MAX_TERMINAL_ENV {
            return self.refuse_terminal(
                &id,
                TerminalRefusal::BadParams(
                    "the command, its arguments and its environment are over 256 KiB",
                ),
            );
        }
        if self.s.terminals.live.len() >= MAX_TERMINALS {
            return self.refuse_terminal(&id, TerminalRefusal::TooMany);
        }
        if self.terminal_requests_waiting() >= MAX_TERMINAL_REQUESTS {
            return self.refuse_terminal(&id, TerminalRefusal::Busy);
        }
        let terminals = &mut self.s.terminals;
        terminals.next = terminals.next.saturating_add(1);
        let terminal = format!("brindle-{}", terminals.next);
        let mut whole: BTreeMap<String, String> = COMMAND_DEFAULTS
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        whole.extend(agent_env);
        whole.extend(env);
        let limit = limit.map_or(TERMINAL_OUTPUT_LIMIT, |limit| {
            usize::try_from(limit)
                .unwrap_or(usize::MAX)
                .min(TERMINAL_OUTPUT_LIMIT)
        });
        terminals.live.insert(
            terminal.clone(),
            Terminal {
                command: bound(clean(&command_line(&command, &args))),
                cwd: path_text(&cwd),
                state: TerminalState::Starting { create: id },
                text: Readback::new(limit),
                waits: Vec::new(),
            },
        );
        self.out.terminals.push(TerminalOp::Start {
            terminal,
            command,
            args,
            env: whole,
            cwd,
        });
        // The line is consumed, and the create waits, before the command
        // starts: a core restart answers it rather than run it again.
        self.mark(Moment::Answered);
    }

    fn terminal_output(&mut self, id: &Id, terminal: &str) {
        let Some(held) = self.s.terminals.live.get(terminal) else {
            return self.refuse_terminal(id, TerminalRefusal::Unknown);
        };
        let line = self.s.rpc.dialect().encode(Request::TerminalOutput {
            id,
            output: held.text.text(),
            truncated: held.text.truncated(),
            exit: held.exit(),
        });
        self.answer_terminal(line);
    }

    fn wait_for_terminal(&mut self, id: Id, terminal: &str) {
        let waiting = self.terminal_requests_waiting();
        let Some(held) = self.s.terminals.live.get_mut(terminal) else {
            return self.refuse_terminal(&id, TerminalRefusal::Unknown);
        };
        if let Some(exit) = held.exit() {
            let line = self
                .s
                .rpc
                .dialect()
                .encode(Request::TerminalExit { id: &id, exit });
            return self.answer_terminal(line);
        }
        if waiting >= MAX_TERMINAL_REQUESTS {
            return self.refuse_terminal(&id, TerminalRefusal::Busy);
        }
        held.waits.push(id);
        self.mark(Moment::Answered);
    }

    fn kill_terminal(&mut self, id: &Id, terminal: &str) {
        let Some(held) = self.s.terminals.live.get(terminal) else {
            return self.refuse_terminal(id, TerminalRefusal::Unknown);
        };
        if held.exit().is_none() {
            self.out.terminals.push(TerminalOp::End {
                terminal: terminal.to_owned(),
            });
        }
        let line = self.s.rpc.dialect().encode(Request::TerminalDone { id });
        self.answer_terminal(line);
    }

    fn release_terminal(&mut self, id: &Id, terminal: &str) {
        let Some(held) = self.s.terminals.live.remove(terminal) else {
            return self.refuse_terminal(id, TerminalRefusal::Unknown);
        };
        if held.exit().is_none() {
            self.out.terminals.push(TerminalOp::End {
                terminal: terminal.to_owned(),
            });
        }
        for wait in &held.waits {
            let line = self.s.rpc.dialect().encode(Request::TerminalRefused {
                id: wait,
                refusal: TerminalRefusal::Released,
            });
            self.out.stdin.extend(line);
        }
        self.close_command_output(terminal, None);
        let line = self.s.rpc.dialect().encode(Request::TerminalDone { id });
        self.answer_terminal(line);
    }

    /// What a command did, for the terminal `terminal` names; nothing for
    /// one the session no longer holds (released, or ended with the
    /// agent's process).
    pub(super) fn command_event(&mut self, terminal: &str, event: CommandEvent<'_>) {
        let Some(held) = self.s.terminals.live.get_mut(terminal) else {
            return;
        };
        match event {
            CommandEvent::Started => {
                let TerminalState::Starting { create } = &held.state else {
                    return;
                };
                let create = create.clone();
                held.state = TerminalState::Running;
                let line = self.s.rpc.dialect().encode(Request::TerminalCreated {
                    id: &create,
                    terminal,
                });
                self.answer_terminal(line);
            }
            CommandEvent::Failed { message } => {
                let Some(create) = held.create().cloned() else {
                    return;
                };
                self.s.terminals.live.remove(terminal);
                let message = bound(clean(message));
                self.refuse_terminal(&create, TerminalRefusal::StartFailed(&message));
            }
            CommandEvent::Output { bytes } => {
                let text = held.text.feed(bytes);
                self.command_output(terminal, &text, None);
            }
            CommandEvent::Exited { code } => self.command_exited(terminal, code),
            CommandEvent::Lost => {
                if let Some(create) = held.create().cloned() {
                    self.s.terminals.live.remove(terminal);
                    let refusal = TerminalRefusal::StartFailed("the command's holder ended");
                    return self.refuse_terminal(&create, refusal);
                }
                self.command_exited(terminal, None);
            }
        }
    }

    /// Terminal `terminal`'s command ended with `code`: its waits are
    /// answered, its row's output closed with the exit; the terminal stays
    /// for the agent to read and release.
    fn command_exited(&mut self, terminal: &str, code: Option<i32>) {
        let Some(held) = self.s.terminals.live.get_mut(terminal) else {
            return;
        };
        if held.exit().is_some() {
            return;
        }
        let exit = CommandExit { code };
        let text = held.text.finish();
        held.state = TerminalState::Exited(exit);
        let waits = std::mem::take(&mut held.waits);
        for wait in &waits {
            let line = self
                .s
                .rpc
                .dialect()
                .encode(Request::TerminalExit { id: wait, exit });
            self.out.stdin.extend(line);
        }
        if !waits.is_empty() {
            self.mark(Moment::Answered);
        }
        let exit = code.map(|code| Exit::Code { code });
        self.command_output(terminal, &text, Some(exit));
    }

    /// Appends `text` to the tool row showing terminal `terminal`, when one
    /// does; `exit`, when set, closes it with that exit (`None` inside:
    /// none known).
    fn command_output(&mut self, terminal: &str, text: &str, exit: Option<Option<Exit>>) {
        let Some(open) = self.s.process.book.outputs.get(terminal) else {
            return;
        };
        let (id, item) = (open.entry, open.item);
        // In `TEXT_CHUNK` pieces, so every event fits a frame.
        let pieces: Vec<&str> = chunks(text).filter(|piece| !piece.is_empty()).collect();
        let last = pieces.len().saturating_sub(1);
        for (at, piece) in pieces.iter().enumerate() {
            self.emit(Event::ToolOutput {
                id,
                item,
                text: (*piece).to_owned(),
                exit: if at == last {
                    exit.clone().flatten()
                } else {
                    None
                },
            });
        }
        if let Some(exit) = exit {
            if pieces.is_empty() {
                self.emit(Event::ToolOutput {
                    id,
                    item,
                    text: String::new(),
                    exit,
                });
            }
            self.s.process.book.outputs.remove(terminal);
        }
    }

    /// Closes the row output terminal `terminal` appends to, if any, with
    /// `exit`.
    fn close_command_output(&mut self, terminal: &str, exit: Option<Exit>) {
        if self.s.process.book.outputs.contains_key(terminal) {
            self.command_output(terminal, "", Some(exit));
        }
    }

    /// A tool call names terminal `terminal` for the first time: its row's
    /// `Output` item, seeded with what the terminal kept, the last
    /// [`ITEM_LIMIT`] of it, and closed when the command has exited. `None`
    /// for a terminal the session doesn't hold.
    pub(super) fn command_item(&self, terminal: &str) -> Option<(ToolItem, bool)> {
        let held = self.s.terminals.live.get(terminal)?;
        let (text, before) = held.text.tail(ITEM_LIMIT);
        let mut output = ToolOutputItem {
            command: Some(held.command.clone()),
            cwd: Some(held.cwd.clone()),
            ..ToolOutputItem::default()
        };
        output.append(text);
        output.omitted = output.omitted.saturating_add(before);
        let exited = held.exit();
        if let Some(exit) = exited {
            output.exit = exit.code.map(|code| Exit::Code { code });
        }
        Some((ToolItem::Output(output), exited.is_none()))
    }

    /// The agent's terminal requests waiting for an answer: creates and
    /// waits.
    fn terminal_requests_waiting(&self) -> usize {
        self.s
            .terminals
            .live
            .values()
            .map(|terminal| usize::from(terminal.create().is_some()) + terminal.waits.len())
            .sum()
    }

    fn answer_terminal(&mut self, line: Vec<u8>) {
        self.out.stdin.extend(line);
        self.mark(Moment::Answered);
    }

    fn refuse_terminal(&mut self, id: &Id, refusal: TerminalRefusal<'_>) {
        let line = self
            .s
            .rpc
            .dialect()
            .encode(Request::TerminalRefused { id, refusal });
        self.answer_terminal(line);
    }

    /// The agent's process is done with (`close_process`): each running
    /// command is ended, its row's output closed, and the terminals are
    /// gone. Their waiting requests are answered only when the process
    /// runs on (`answer`).
    pub(super) fn end_terminals(&mut self, answer: bool) {
        let live = std::mem::take(&mut self.s.terminals.live);
        for (terminal, held) in live {
            if held.exit().is_none() {
                self.out.terminals.push(TerminalOp::End {
                    terminal: terminal.clone(),
                });
            }
            if answer {
                for id in held.waiting() {
                    let refusal = TerminalRefusal::StartFailed(HANDLING_FAILED);
                    let line = self
                        .s
                        .rpc
                        .dialect()
                        .encode(Request::TerminalRefused { id: &id, refusal });
                    self.out.stdin.extend(line);
                }
            }
            self.close_command_output(&terminal, None);
        }
    }

    /// The core restarted, and the commands it ran for this session were
    /// ended with it (decision 5): each request waiting on one is answered
    /// once, their rows' outputs are closed, and the log says so.
    pub(super) fn terminals_lost(&mut self) {
        let live = std::mem::take(&mut self.s.terminals.live);
        if live.is_empty() {
            return;
        }
        let count = live.len();
        for (terminal, held) in live {
            for id in held.waiting() {
                let line = self.s.rpc.dialect().encode(Request::TerminalRefused {
                    id: &id,
                    refusal: TerminalRefusal::Restarted,
                });
                self.out.stdin.extend(line);
            }
            self.close_command_output(&terminal, None);
        }
        let commands = if count == 1 {
            "a command".to_owned()
        } else {
            format!("{count} commands")
        };
        self.notice(
            NoticeLevel::Warning,
            format!("the terminal server restarted and ended {commands} it ran for the agent"),
        );
        // The answers reach the agent after the checkpoint that drops them.
        self.mark(Moment::Answered);
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::json;
    use brindle_transcript::{Entry, Output as Item};

    use super::super::harness::*;
    use super::super::{Input, Output};
    use super::*;
    use crate::acp::checkpoint;

    /// Ready in `s1`, offered terminals from an environment of `HOME` and
    /// `TERM`.
    fn offered() -> Agent {
        let mut agent = Agent::new();
        let env = BTreeMap::from([
            ("HOME".to_owned(), "/home/u".to_owned()),
            ("TERM".to_owned(), "xterm-256color".to_owned()),
        ]);
        assert!(agent.s.offer_terminals(Some(&env)));
        agent.step(Input::Spawned);
        assert_eq!(
            agent.last("initialize")["params"]["clientCapabilities"]["terminal"],
            json!(true)
        );
        agent.feed(&initialized(1, both()));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        agent
    }

    fn request(id: u64, method: &str, params: Value) -> String {
        json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
    }

    fn create(agent: &mut Agent, id: u64, params: Value) -> Output {
        let mut params = params;
        params["sessionId"] = json!("s1");
        agent.feed(&request(id, "terminal/create", params))
    }

    fn on(agent: &mut Agent, id: u64, method: &str, terminal: &str) -> Output {
        agent.feed(&request(
            id,
            method,
            json!({"sessionId": "s1", "terminalId": terminal}),
        ))
    }

    fn event(agent: &mut Agent, terminal: &str, event: CommandEvent<'_>) -> Output {
        agent.step(Input::Terminal { terminal, event })
    }

    /// The last line written that answers request `id`.
    fn answer(agent: &Agent, id: u64) -> Value {
        agent
            .sent
            .iter()
            .rev()
            .find(|line| line["id"] == id && line.get("method").is_none())
            .cloned()
            .unwrap_or_else(|| panic!("request {id} wasn't answered: {:?}", agent.sent))
    }

    fn answered(agent: &Agent, id: u64) -> bool {
        agent
            .sent
            .iter()
            .any(|line| line["id"] == id && line.get("method").is_none())
    }

    /// A created terminal whose command started: its id.
    fn started(agent: &mut Agent, id: u64, params: Value) -> String {
        let out = create(agent, id, params);
        let [TerminalOp::Start { terminal, .. }] = out.terminals.as_slice() else {
            panic!("no start: {:?}", out.terminals);
        };
        let terminal = terminal.clone();
        event(agent, &terminal, CommandEvent::Started);
        terminal
    }

    #[test]
    fn a_session_not_offered_terminals_answers_method_not_found() {
        let mut agent = Agent::ready();
        assert_eq!(
            agent.last("initialize")["params"]["clientCapabilities"].get("terminal"),
            None
        );
        let out = create(&mut agent, 7, json!({"command": "ls"}));
        assert!(out.terminals.is_empty());
        assert_eq!(answer(&agent, 7)["error"]["code"], -32601);
    }

    /// Decisions 3 and 8: the command runs with the defaults, then the
    /// agent's environment, then the request's, in the directory asked
    /// for or the session's; its create is answered once it starts.
    #[test]
    fn a_create_starts_the_command_and_is_answered_when_it_runs() {
        let mut agent = offered();
        let out = create(
            &mut agent,
            7,
            json!({"command": "sh", "args": ["-c", "make test"], "env": [{"name": "CI", "value": "1"}, {"name": "TERM", "value": "vt100"}]}),
        );
        assert_eq!(
            out.terminals,
            vec![TerminalOp::Start {
                terminal: "brindle-1".into(),
                command: "sh".into(),
                args: vec!["-c".into(), "make test".into()],
                env: BTreeMap::from([
                    ("CI".to_owned(), "1".to_owned()),
                    ("GIT_PAGER".to_owned(), "cat".to_owned()),
                    ("HOME".to_owned(), "/home/u".to_owned()),
                    ("PAGER".to_owned(), "cat".to_owned()),
                    ("TERM".to_owned(), "vt100".to_owned()),
                ]),
                cwd: "/home/u/src".into(),
            }]
        );
        assert_eq!(out.checkpoint, Some(Moment::Answered));
        assert!(!answered(&agent, 7));
        event(&mut agent, "brindle-1", CommandEvent::Started);
        assert_eq!(
            answer(&agent, 7)["result"],
            json!({"terminalId": "brindle-1"})
        );
        // Ids go on; a directory is taken as asked.
        let out = create(&mut agent, 8, json!({"command": "ls", "cwd": "/tmp"}));
        let [
            TerminalOp::Start {
                terminal, cwd, env, ..
            },
        ] = out.terminals.as_slice()
        else {
            panic!("{:?}", out.terminals);
        };
        assert_eq!((terminal.as_str(), cwd.as_str()), ("brindle-2", "/tmp"));
        assert_eq!(env.get("TERM").map(String::as_str), Some("xterm-256color"));
    }

    #[test]
    fn a_create_that_cant_start_is_refused_with_the_reason() {
        let mut agent = offered();
        create(&mut agent, 7, json!({"command": "nope"}));
        let message = "can't run nope: No such file or directory";
        event(&mut agent, "brindle-1", CommandEvent::Failed { message });
        let error = &answer(&agent, 7)["error"];
        assert_eq!(
            (error["code"].clone(), error["message"].clone()),
            (json!(-32603), json!(message))
        );
        on(&mut agent, 8, "terminal/output", "brindle-1");
        assert_eq!(answer(&agent, 8)["error"]["code"], -32602);
    }

    #[test]
    fn bad_creates_are_refused_and_start_nothing() {
        let mut agent = offered();
        for (id, params) in [
            (7, json!({"command": ""})),
            (8, json!({"command": "ls", "cwd": "src"})),
            (9, json!({"command": 3})),
            (
                10,
                json!({"command": "ls", "args": ["x".repeat(MAX_TERMINAL_ENV)]}),
            ),
        ] {
            let out = create(&mut agent, id, params);
            assert!(out.terminals.is_empty(), "{id}");
            assert_eq!(answer(&agent, id)["error"]["code"], -32602, "{id}");
        }
        for id in 11..11 + MAX_TERMINALS as u64 {
            started(&mut agent, id, json!({"command": "sleep"}));
        }
        let out = create(&mut agent, 99, json!({"command": "sleep"}));
        assert!(out.terminals.is_empty());
        let error = &answer(&agent, 99)["error"];
        assert_eq!(error["code"], -32603);
        assert_eq!(
            error["message"],
            "an agent holds at most 8 terminals; release one first"
        );
    }

    #[test]
    fn waiting_requests_are_bounded() {
        let mut agent = offered();
        let terminal = started(&mut agent, 7, json!({"command": "sleep"}));
        for id in 0..MAX_TERMINAL_REQUESTS as u64 {
            on(&mut agent, 100 + id, "terminal/wait_for_exit", &terminal);
            assert!(!answered(&agent, 100 + id));
        }
        on(&mut agent, 99, "terminal/wait_for_exit", &terminal);
        assert_eq!(
            answer(&agent, 99)["error"]["message"],
            "at most 16 terminal requests may wait at once"
        );
        event(
            &mut agent,
            &terminal,
            CommandEvent::Exited { code: Some(2) },
        );
        for id in 0..MAX_TERMINAL_REQUESTS as u64 {
            assert_eq!(
                answer(&agent, 100 + id)["result"],
                json!({"exitCode": 2, "signal": null})
            );
        }
    }

    /// Decision 4: plain text, kept to the agent's limit from the front.
    #[test]
    fn output_reads_back_as_plain_text_within_the_limit() {
        let mut agent = offered();
        let terminal = started(
            &mut agent,
            7,
            json!({"command": "make", "outputByteLimit": 12}),
        );
        event(
            &mut agent,
            &terminal,
            CommandEvent::Output {
                bytes: b"\x1b[1mok\x1b[0m 1\r\n",
            },
        );
        on(&mut agent, 8, "terminal/output", &terminal);
        assert_eq!(
            answer(&agent, 8)["result"],
            json!({"output": "ok 1\n", "truncated": false})
        );
        event(
            &mut agent,
            &terminal,
            CommandEvent::Output {
                bytes: b"ok 2\r\nok 3\r\n",
            },
        );
        on(&mut agent, 9, "terminal/output", &terminal);
        assert_eq!(
            answer(&agent, 9)["result"],
            json!({"output": "1\nok 2\nok 3\n", "truncated": true})
        );
        event(&mut agent, &terminal, CommandEvent::Exited { code: None });
        on(&mut agent, 10, "terminal/output", &terminal);
        assert_eq!(
            answer(&agent, 10)["result"]["exitStatus"],
            json!({"exitCode": null, "signal": null})
        );
        // A limit past the server's is the server's.
        let terminal = started(
            &mut agent,
            11,
            json!({"command": "ls", "outputByteLimit": u64::MAX}),
        );
        assert_eq!(
            agent.s.terminals.live[&terminal].text.limit,
            TERMINAL_OUTPUT_LIMIT
        );
    }

    #[test]
    fn a_wait_after_the_exit_is_answered_at_once() {
        let mut agent = offered();
        let terminal = started(&mut agent, 7, json!({"command": "true"}));
        event(
            &mut agent,
            &terminal,
            CommandEvent::Exited { code: Some(0) },
        );
        on(&mut agent, 8, "terminal/wait_for_exit", &terminal);
        assert_eq!(
            answer(&agent, 8)["result"],
            json!({"exitCode": 0, "signal": null})
        );
        // A lost holder is an exit with nothing known.
        let terminal = started(&mut agent, 9, json!({"command": "sleep"}));
        on(&mut agent, 10, "terminal/wait_for_exit", &terminal);
        event(&mut agent, &terminal, CommandEvent::Lost);
        assert_eq!(
            answer(&agent, 10)["result"],
            json!({"exitCode": null, "signal": null})
        );
    }

    #[test]
    fn kill_ends_the_command_and_release_forgets_the_terminal() {
        let mut agent = offered();
        let terminal = started(&mut agent, 7, json!({"command": "sleep"}));
        on(&mut agent, 8, "terminal/wait_for_exit", &terminal);
        let out = on(&mut agent, 9, "terminal/kill", &terminal);
        assert_eq!(
            out.terminals,
            vec![TerminalOp::End {
                terminal: terminal.clone()
            }]
        );
        assert_eq!(answer(&agent, 9)["result"], json!({}));
        // Killed, it still reads back and waits for its exit.
        on(&mut agent, 10, "terminal/output", &terminal);
        assert!(answered(&agent, 10) && !answered(&agent, 8));
        event(&mut agent, &terminal, CommandEvent::Exited { code: None });
        assert_eq!(answer(&agent, 8)["result"]["exitCode"], json!(null));
        // An exited command's release ends nothing.
        let out = on(&mut agent, 11, "terminal/release", &terminal);
        assert!(out.terminals.is_empty());
        assert_eq!(answer(&agent, 11)["result"], json!({}));
        on(&mut agent, 12, "terminal/output", &terminal);
        assert_eq!(answer(&agent, 12)["error"]["code"], -32602);
        // A running one's ends it, and its waits are refused.
        let terminal = started(&mut agent, 13, json!({"command": "sleep"}));
        on(&mut agent, 14, "terminal/wait_for_exit", &terminal);
        let out = on(&mut agent, 15, "terminal/release", &terminal);
        assert_eq!(
            out.terminals,
            vec![TerminalOp::End {
                terminal: terminal.clone()
            }]
        );
        assert_eq!(
            answer(&agent, 14)["error"]["message"],
            "the terminal was released"
        );
        // Its exit, still to come, changes nothing.
        let before = agent.sent.len();
        event(
            &mut agent,
            &terminal,
            CommandEvent::Exited { code: Some(1) },
        );
        assert_eq!(agent.sent.len(), before);
    }

    /// Decision 5: the agent's exit ends its running commands and forgets
    /// every terminal; nothing waiting is answered, since no one reads it.
    #[test]
    fn the_agents_exit_ends_its_commands() {
        let mut agent = offered();
        let running = started(&mut agent, 7, json!({"command": "sleep"}));
        let exited = started(&mut agent, 8, json!({"command": "true"}));
        event(&mut agent, &exited, CommandEvent::Exited { code: Some(0) });
        on(&mut agent, 9, "terminal/wait_for_exit", &running);
        let before = agent.sent.len();
        let out = agent.exit();
        assert_eq!(
            out.terminals,
            vec![TerminalOp::End {
                terminal: running.clone()
            }]
        );
        assert_eq!(agent.sent.len(), before);
        assert!(agent.s.terminals.live.is_empty());
        // A restarted agent is offered them again, and ids go on.
        agent.restart();
        assert_eq!(
            agent.last("initialize")["params"]["clientCapabilities"]["terminal"],
            json!(true)
        );
    }

    /// A failed handling leaves the agent running: what waits is answered.
    #[test]
    fn a_failed_handling_answers_what_waits() {
        let mut agent = offered();
        let terminal = started(&mut agent, 7, json!({"command": "sleep"}));
        on(&mut agent, 8, "terminal/wait_for_exit", &terminal);
        let out = agent.step(Input::Fault {
            reason: "boom".into(),
        });
        assert_eq!(out.terminals, vec![TerminalOp::End { terminal }]);
        assert_eq!(answer(&agent, 8)["error"]["message"], HANDLING_FAILED);
    }

    /// Decision 4: a tool call naming the terminal shows what it kept, its
    /// command and directory, then appends and closes with its exit.
    #[test]
    fn a_tool_call_naming_a_terminal_shows_its_output() {
        let mut agent = offered();
        agent.turn("run the tests");
        let terminal = started(
            &mut agent,
            7,
            json!({"command": "cargo", "args": ["test"], "cwd": "/w"}),
        );
        event(
            &mut agent,
            &terminal,
            CommandEvent::Output {
                bytes: b"running 3 tests\r\n",
            },
        );
        agent.feed(&update(json!({
            "sessionUpdate": "tool_call", "toolCallId": "c1", "title": "cargo test",
            "kind": "execute", "status": "in_progress",
            "content": [{"type": "terminal", "terminalId": terminal}],
        })));
        let output = |agent: &Agent| match content_of(&tool_entry(agent, "c1")).as_slice() {
            [ToolItem::Output(output)] => output.clone(),
            other => panic!("{other:?}"),
        };
        let shown = output(&agent);
        assert_eq!(shown.command.as_deref(), Some("cargo test"));
        assert_eq!(shown.cwd.as_deref(), Some("/w"));
        assert_eq!(&*shown.text, "running 3 tests\n");
        event(
            &mut agent,
            &terminal,
            CommandEvent::Output {
                bytes: b"test ok\r\n",
            },
        );
        assert_eq!(&*output(&agent).text, "running 3 tests\ntest ok\n");
        event(
            &mut agent,
            &terminal,
            CommandEvent::Exited { code: Some(101) },
        );
        let done = output(&agent);
        assert_eq!(done.exit, Some(Exit::Code { code: 101 }));
        assert!(!agent.s.process.book.outputs.contains_key(&terminal));
        // A call naming an exited terminal shows it whole, closed.
        agent.feed(&update(json!({
            "sessionUpdate": "tool_call", "toolCallId": "c2", "title": "again",
            "kind": "execute", "status": "completed",
            "content": [{"type": "terminal", "terminalId": terminal}],
        })));
        let again = match content_of(&tool_entry(&agent, "c2")).as_slice() {
            [ToolItem::Output(output)] => output.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(again, Item { ..done });
    }

    /// Decisions 5 and 10: the checkpoint keeps the offer, the ids and the
    /// waiting requests; the adopting core answers them once and says so.
    #[test]
    fn a_core_restart_answers_what_waited_on_its_commands() {
        let mut agent = offered();
        let running = started(&mut agent, 7, json!({"command": "sleep"}));
        on(&mut agent, 8, "terminal/wait_for_exit", &running);
        create(&mut agent, 9, json!({"command": "slow-to-start"}));
        let bytes = checkpoint::encode(&agent.s).expect("it fits").bytes;
        let restored = checkpoint::decode(&bytes, agent.now).expect("it reads");
        assert_eq!(restored, agent.s);
        let adopted = checkpoint::adopt(&bytes, false, "/home/u/src", "0.3.0", agent.now);
        assert!(adopted.session.offers_terminals());
        assert!(adopted.session.terminals.live.is_empty());
        assert_eq!(adopted.session.terminals.next, 2);
        let lines: Vec<Value> = adopted
            .output
            .stdin
            .split(|b| *b == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice(line).unwrap_or_default())
            .collect();
        let ids: Vec<&Value> = lines.iter().map(|line| &line["id"]).collect();
        assert_eq!(ids, [&json!(8), &json!(9)]);
        assert!(lines.iter().all(|line| line["error"]["message"]
            == "the terminal server restarted and ended the command"));
        assert!(adopted.output.events.iter().any(|event| matches!(
            event,
            Event::Added { entry: Entry::Notice { text, .. }, .. }
                if text == "the terminal server restarted and ended 2 commands it ran for the agent"
        )));
        // Not offered, nothing is written for terminals.
        let plain = Agent::ready();
        let bytes = checkpoint::encode(&plain.s).expect("it fits").bytes;
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("terminal_env") && !text.contains("\"terminals\""));
    }

    #[test]
    fn a_readback_keeps_the_last_bytes_at_a_character_boundary() {
        let mut back = Readback::new(6);
        back.push("hello");
        assert_eq!((back.text(), back.truncated()), ("hello", false));
        back.push(" wörld!");
        // 13 bytes; the last 5 start inside `ö`, so 4 are kept.
        let mut back5 = Readback::new(5);
        back5.push("hello wörld!");
        assert_eq!(back5.text(), "rld!");
        assert_eq!(back.text(), "örld!");
        assert!(back.truncated());
        assert_eq!(
            back.dropped as usize + back.text().len(),
            "hello wörld!".len()
        );
        // A long output stays within its limit and is compacted.
        let mut long = Readback::new(100);
        for _ in 0..10_000 {
            long.push("0123456789");
        }
        assert_eq!(long.text().len(), 100);
        assert!(long.buf.len() <= 100 + 4096 + 10);
        assert_eq!(long.dropped, 100_000 - 100);
        let (tail, before) = long.tail(30);
        assert_eq!((tail.len(), before), (30, 100_000 - 30));
    }

    #[test]
    fn absolute_paths_are_posix_drive_and_unc_ones() {
        for path in ["/", "/home/u", r"C:\Users\u", "c:/src", r"\\server\share"] {
            assert!(absolute(path), "{path}");
        }
        for path in ["", "src", "./src", "C:", "C:src", r"\src", "~/src"] {
            assert!(!absolute(path), "{path}");
        }
    }

    #[test]
    fn a_command_line_quotes_what_a_shell_would_split() {
        assert_eq!(command_line("ls", &[]), "ls");
        assert_eq!(
            command_line("sh", &["-c".into(), "echo it's".into(), String::new()]),
            r"sh -c 'echo it'\''s' ''"
        );
    }

    #[test]
    fn an_environment_past_the_bound_offers_no_terminals() {
        let mut session = AgentSession::new("/w".into(), "0.3.0".into());
        assert!(!session.offers_terminals());
        let small = BTreeMap::from([("HOME".to_owned(), "/home/u".to_owned())]);
        assert!(session.offer_terminals(Some(&small)));
        let large = BTreeMap::from([("X".to_owned(), "x".repeat(MAX_TERMINAL_ENV))]);
        assert!(!session.offer_terminals(Some(&large)));
        assert_eq!(session.terminals.offer, Offer::Off);
        assert!(!session.offer_terminals(None));
    }
}
