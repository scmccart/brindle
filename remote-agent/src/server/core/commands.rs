//! The commands the core runs for its agents (OpenSpec change
//! `agents-client-terminals`, design decision 9): the shell that applies
//! the reducer's [`TerminalOp`]s and hands each command's holder events
//! back to its agent's reducer as [`Input::Terminal`].
//!
//! - **Holder sessions, not sessions.** A command is an ordinary PTY
//!   session of the agent's own holder (`SPAWN`, [`COMMAND_COLS`] by
//!   [`COMMAND_ROWS`]), under an id from the same space as the core's
//!   sessions, its meta naming its agent's key (`SessionMeta::agent`).
//!   It is kept in [`Core::commands`], apart from the sessions, so it is
//!   never listed, attached, killed by a client or checkpointed.
//! - **Its lifetime is its agent's process.** The reducer ends it
//!   ([`TerminalOp::End`]: a hang-up) on a kill, a release and any end of
//!   the agent's process; its holder's `EXITED` (or the holder's loss)
//!   forgets it. It pauses with its agent's session.
//! - **A core restart ends it.** A holder session whose meta names an
//!   agent is hung up when it is adopted ([`Core::adopt_command`]), and
//!   its agent's reducer answers what waited on it
//!   ([`Input::TerminalsLost`], stepped by `checkpoint::adopt`).

use brindle_remote_protocol::SessionId;
use brindle_remote_protocol::holder::{self as h1, SessionMeta, ToHolder};

use super::sessions::{command_line, session_key, unix_now};
use super::{Core, log};
use crate::acp::reduce::{COMMAND_COLS, COMMAND_ROWS, CommandEvent, Input, TerminalOp};
use crate::server::event_loop::{EventLoop, Token};

/// A command the core runs for an agent.
pub(in crate::server) struct CommandSession {
    /// The holder it runs on: its agent's.
    holder: Token,
    /// Its agent's session and terminal id; `None` for one a previous core
    /// started, adopted only to be hung up.
    owner: Option<(SessionId, String)>,
    /// Whether it was hung up.
    hung_up: bool,
}

impl<L: EventLoop> Core<L> {
    /// Applies agent session `agent`'s terminal ops, in order.
    pub(super) fn apply_terminal_ops(&mut self, agent: SessionId, ops: Vec<TerminalOp>) {
        for op in ops {
            match op {
                TerminalOp::Start {
                    terminal,
                    command,
                    args,
                    env,
                    cwd,
                } => self.start_command(agent, terminal, command, args, env, cwd),
                TerminalOp::End { terminal } => {
                    let found = self.commands.iter().find_map(|(&id, command)| {
                        (command.owner.as_ref() == Some(&(agent, terminal.clone()))).then_some(id)
                    });
                    if let Some(id) = found {
                        self.hang_up_command(id);
                    }
                }
            }
        }
    }

    /// Starts terminal `terminal`'s command on agent session `agent`'s
    /// holder; a start that can't be sent fails at once.
    fn start_command(
        &mut self,
        agent: SessionId,
        terminal: String,
        command: String,
        args: Vec<String>,
        env: std::collections::BTreeMap<String, String>,
        cwd: String,
    ) {
        let Some(session) = self.sessions.get(&agent) else {
            return;
        };
        let (holder, paused) = (session.holder, session.paused);
        let meta = SessionMeta {
            agent: Some(session.meta.key.clone()),
            command: command_line(Some(&command), &args),
            cwd: Some(cwd.clone()),
            key: session_key(),
            started: unix_now(),
            ..SessionMeta::default()
        };
        let id = self.allocate_id();
        log!("session {agent}: runs {terminal} for its agent as session {id}");
        let message = ToHolder::Spawn(h1::Spawn {
            session: id,
            command: Some(command),
            args,
            cwd: Some(cwd),
            env,
            cols: COMMAND_COLS,
            rows: COMMAND_ROWS,
            cell_w: 0,
            cell_h: 0,
            meta: meta.to_value(),
        });
        if !self.send_holder(holder, message) {
            let event = CommandEvent::Failed {
                message: "the terminal server couldn't reach the agent's holder",
            };
            self.agent_step(
                agent,
                Input::Terminal {
                    terminal: &terminal,
                    event,
                },
            );
            return;
        }
        self.commands.insert(
            id,
            CommandSession {
                holder,
                owner: Some((agent, terminal)),
                hung_up: false,
            },
        );
        if paused {
            self.send_holder(holder, ToHolder::Pause(h1::SessionRef { session: id }));
        }
    }

    /// Hangs command `id` up, once.
    fn hang_up_command(&mut self, id: SessionId) {
        let Some(command) = self.commands.get_mut(&id) else {
            return;
        };
        if command.hung_up {
            return;
        }
        command.hung_up = true;
        let holder = command.holder;
        self.send_holder(holder, ToHolder::Hangup(h1::SessionRef { session: id }));
    }

    /// Whether `id` is one of the core's commands, on `holder`; a report
    /// of one from another holder is logged.
    pub(super) fn is_command(&self, holder: Token, id: SessionId) -> bool {
        match self.commands.get(&id) {
            Some(command) if command.holder == holder => true,
            Some(_) => {
                log!("holder {holder} reported command {id}, which isn't its");
                true
            }
            None => false,
        }
    }

    /// The ids of agent session `agent`'s commands.
    pub(super) fn commands_of(&self, agent: SessionId) -> Vec<SessionId> {
        self.commands
            .iter()
            .filter(|(_, command)| {
                command
                    .owner
                    .as_ref()
                    .is_some_and(|(owner, _)| *owner == agent)
            })
            .map(|(&id, _)| id)
            .collect()
    }

    /// A holder event for command `id`: stepped as its agent's, and the
    /// command forgotten once it has ended.
    pub(super) fn command_event(&mut self, holder: Token, id: SessionId, event: CommandEvent<'_>) {
        let Some(command) = self.commands.get(&id) else {
            return;
        };
        if command.holder != holder {
            return;
        }
        let ended = match event {
            CommandEvent::Started | CommandEvent::Output { .. } => false,
            CommandEvent::Failed { .. } | CommandEvent::Exited { .. } | CommandEvent::Lost => true,
        };
        let owner = if ended {
            self.commands.remove(&id).and_then(|command| command.owner)
        } else {
            command.owner.clone()
        };
        if let CommandEvent::Exited { code } = event {
            log!("command {id}: exited ({code:?})");
        }
        if let Some((agent, terminal)) = owner {
            self.agent_step(
                agent,
                Input::Terminal {
                    terminal: &terminal,
                    event,
                },
            );
        }
    }

    /// Holder `holder` is gone, and the commands it ran with it.
    pub(super) fn holder_commands_lost(&mut self, holder: Token) {
        let lost: Vec<SessionId> = self
            .commands
            .iter()
            .filter(|(_, command)| command.holder == holder)
            .map(|(&id, _)| id)
            .collect();
        for id in lost {
            self.command_event(holder, id, CommandEvent::Lost);
        }
    }

    /// A held session a new core adopts whose meta names an agent: a
    /// command the last core ran, hung up now (decision 5). One that
    /// already exited is left to its holder. Returns whether `held` was
    /// one.
    pub(super) fn adopt_command(&mut self, holder: Token, held: &h1::HeldSession) -> bool {
        let meta = SessionMeta::from_value(&held.meta).unwrap_or_else(|fault| fault.read);
        if meta.agent.is_none() {
            return false;
        }
        let id = held.session;
        if held.exit.is_some() {
            log!("command {id}: ended while no core ran");
            return true;
        }
        log!("command {id}: a previous core ran it for an agent; hung up");
        self.commands.insert(
            id,
            CommandSession {
                holder,
                owner: None,
                hung_up: false,
            },
        );
        self.hang_up_command(id);
        true
    }

    /// Hangs up every command (the core stops).
    pub(super) fn hang_up_commands(&mut self) {
        let ids: Vec<SessionId> = self.commands.keys().copied().collect();
        for id in ids {
            self.hang_up_command(id);
        }
    }
}
