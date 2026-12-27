use brindle_remote_protocol::client::{OptionValue, Suggestions};
use brindle_transcript::{
    AgentState, Continuation, Conversation, Event, HoldReason, LimitHit, NoticeLevel, NoticeWeight, QuestionOutcome,
    StartStage, StopReason, TurnState, clean,
};

use crate::acp::forms::{Continued, Failure, Offered};
use crate::acp::limits::MAX_SESSION_ID;
use crate::acp::share::Greeted;
use crate::agent_files::Source;
use crate::usage::{Origin, bounded};

use super::clear::{self, Clearing, Via};
use super::instructions::{self, Instructions};
use super::list::MAX_LISTED_ID;
use super::login::{AfterLogin, Login};
use super::options::Compare;
use super::restore::{KeptValue, brought_refusal};
use super::text::{agent_name, bound};
use super::{Answer, Moment, Process, Refused, Release, Restart, Step, muted_notice};

/// Where the agent's ACP conversation is: what the transcript's
/// [`AgentState`] can't say (which start request is out, the ACP session
/// id, why the agent failed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    /// Waiting for its agent process: for the holder to start it, or for
    /// its greeting's answer (OpenSpec change `agents-shared-process`,
    /// decision 5); what the session starts once it has joined. No line of
    /// the process is the session's yet.
    Spawning { start: Start },
    /// `session/new` is sent and not answered: for a clear, with what it
    /// carries (OpenSpec change `agents-clear-rename`, decision 3), the log
    /// still the old conversation's until the answer.
    Creating {
        greeting: Greeting,
        clearing: Option<Clearing>,
    },
    /// `session/resume` of conversation `conversation` is sent and not
    /// answered (OpenSpec change `agents-session-recovery`, decision 2).
    /// `log` says whether the log holds the conversation's earlier
    /// messages: a fresh one gets a notice that it doesn't. `origin` is
    /// the continue's (OpenSpec change `agents-reducer-phase-flags`,
    /// decision 2).
    Resuming {
        greeting: Greeting,
        conversation: String,
        log: Log,
        origin: ContinueOrigin,
    },
    /// `session/load` of conversation `conversation` is sent and not
    /// answered: the agent replays it first, muted or shown, until `end`
    /// says the replay is over (OpenSpec change `agents-air-extensions`,
    /// decision 10). `origin` is the continue's, as in `Resuming`.
    Loading {
        greeting: Greeting,
        conversation: String,
        replay: Replay,
        end: ReplayEnd,
        origin: ContinueOrigin,
    },
    /// A new conversation's starting values are being set before the agent
    /// is ready in the ACP session `session` (OpenSpec change
    /// `agents-option-defaults`, decision 12), or a continued one's kept
    /// values set back (`agents-option-restore`, decision 11), as `applied`
    /// says: the set of option `option` to `value` is out
    /// ([`Purpose::Starting`]), the rest are the session's `starting` or
    /// `restoring`. With none out the agent is ready instead, so this phase
    /// always awaits one answer.
    Applying {
        session: String,
        greeting: Greeting,
        option: String,
        value: OptionValue,
        applied: Applied,
    },
    /// Takes prompts in the ACP session `session`.
    Ready { session: String },
    /// Initialized with [`Start::Choose`]: no ACP session yet, and nothing
    /// is sent until a client chooses a conversation to continue, or a new
    /// one (OpenSpec change `agents-session-list`, decision 1). Lists are
    /// taken.
    Choosing { greeting: Greeting },
    /// The agent answered `-32000` (decision 17): it waits for a client to
    /// choose one of its login methods (OpenSpec change `agents-login`,
    /// decision 4), and nothing else is sent.
    LoginRequired(Login),
    /// `authenticate` with login method `method` is out
    /// ([`Purpose::Authenticate`] in [`Rpc::outgoing`]), awaited however
    /// long it takes.
    LoggingIn { login: Login, method: String },
    /// `AGENT_RESTART` while the agent needed a login (`agents-login`
    /// decision 8): the agent is hung up, nothing more is read from it, and
    /// once it has exited the core steps [`Input::Restart`] again to spawn
    /// it anew with `start`. Should its exit be stepped instead (the
    /// restart was dropped: the session closed, or its client left), it
    /// ends as any agent does.
    Restarting { start: Start, restart: Restart },
    /// The start failed (another ACP version, or an error or unreadable
    /// answer to `initialize`, `session/new`, `session/resume` or
    /// `session/load`, or a continue the agent offers no way to make;
    /// decision 4): the agent is hung up, and its exit leaves the failed
    /// state, adding its stderr as a notice.
    Refused,
    /// The core's handling of this agent failed (decision 13), or its
    /// checkpoint couldn't be restored (decision 11): its lines are
    /// ignored, and it runs until the session is closed.
    Broken,
    /// The agent's process ended.
    Exited,
    /// The agent's holder ended, and the agent with it.
    Lost,
}

/// Whose values [`Phase::Applying`] sets (OpenSpec change
/// `agents-option-restore`, decision 11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applied {
    /// A new conversation's starting values (`agents-option-defaults`).
    Starting,
    /// A continued conversation's kept values, set back: no mode notice
    /// until the last is done (decision 9).
    Restoring,
    /// A cleared conversation's values, carried into the new one in a
    /// restore's order with its notices, but none for a value set
    /// (OpenSpec change `agents-clear-rename`, decision 3); then the old
    /// ACP session `close` is closed, when there is one to close.
    Clearing { close: Option<String> },
}

/// What a spawned agent starts: a new conversation, or one it continues
/// (decisions 2 and 4 of `agents-session-recovery`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    /// `session/new` in the session's directory.
    New,
    /// `session/resume` or `session/load` of `conversation`, whichever the
    /// new agent offers, into the log kept from its earlier agent or into a
    /// fresh one. `origin` says who asked for it.
    Continue {
        conversation: Conversation,
        log: Log,
        origin: ContinueOrigin,
    },
    /// Nothing after `initialize`: the session waits in
    /// [`Phase::Choosing`] (`agents-session-list`).
    Choose,
    /// `session/new` for a clear (OpenSpec change `agents-clear-rename`,
    /// decision 3): its answer cuts the log, and the values are carried.
    Clear(Clearing),
}

/// Who asked for a continue: it decides what the agent's refusal of it
/// does (`agents-session-list` decision 11). It travels with the continue
/// ([`Start::Continue`], [`Phase::Resuming`], [`Phase::Loading`], and a
/// login's [`AfterLogin::Start`]), so no phase without a continue out can
/// claim one was chosen (OpenSpec change `agents-reducer-phase-flags`,
/// decision 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContinueOrigin {
    /// A client picked it in [`Phase::Choosing`]: a refusal returns there,
    /// with the agent's message. Only a choice makes it, always into the
    /// choosing session's fresh log.
    Chosen,
    /// The spawn, a restart or a login's restart named it: a refusal
    /// fails the agent.
    Named,
}

/// Whether a continued conversation's log is the session's own, kept from
/// its earlier agent (`AGENT_RESTART`), or a fresh one in a new session
/// whose server no longer had it (`SPAWN_AGENT` with a conversation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Log {
    Kept,
    Fresh,
}

/// What a `session/load`'s replay does to the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Replay {
    /// A kept log already holds it: each update is counted, not applied.
    Muted { updates: u64 },
    /// A fresh log takes it as ordinary updates.
    Shown,
}

/// Whether a load's replay is over (AIR's `loadReplayEnd`;
/// `agents-air-extensions`, decision 10): until the agent says so it is
/// `Open`, and every update is the replay's; once `Seen`, updates until the
/// load's answer are applied as live ones and no longer counted. The load's
/// answer still ends the phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayEnd {
    Open,
    Seen,
}

/// What `initialize` said that the agent's ready state and conversation
/// carry: its name and version, what it offers for continuing, whether it
/// takes a conversation's title (`agents-session-info`, decision 8), and
/// whether it takes a message into its running turn (`agents-prompt-ghost-text-send-now`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Greeting {
    pub name: Option<String>,
    pub version: Option<String>,
    pub continuation: Continuation,
    pub retitle: bool,
    pub steering: bool,
}

/// How a continue goes on once the new agent has answered `initialize`
/// (decision 2's table), from what that agent offers, not the earlier one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// `session/resume`.
    Resume,
    /// `session/load`, its replay muted or shown.
    Load { replay: Replay },
    /// Neither is offered: the continue fails.
    Neither,
}

/// Decision 2's table: a kept log resumes when it can and otherwise loads
/// muted; a fresh log loads (shown) when it can and otherwise resumes.
pub fn choose(log: Log, offered: Continuation) -> Choice {
    match (log, offered) {
        (Log::Kept, Continuation::ResumeAndLoad | Continuation::Resume)
        | (Log::Fresh, Continuation::Resume) => Choice::Resume,
        (Log::Kept, Continuation::Load) => Choice::Load {
            replay: Replay::Muted { updates: 0 },
        },
        (Log::Fresh, Continuation::ResumeAndLoad | Continuation::Load) => Choice::Load {
            replay: Replay::Shown,
        },
        (Log::Kept | Log::Fresh, Continuation::Neither) => Choice::Neither,
    }
}

/// The notice an `AGENT_RESTART` adds before the agent starts again.
pub const RESTARTED: &str = "the agent was started again to continue the conversation";

/// The notice an `AGENT_RESTART` of an agent that needed a login adds
/// (`agents-login` decision 8).
pub const RESTARTED_AFTER_LOGIN: &str = "the agent is started again after its login";

/// The notice when the agent refused a session in its shared process and
/// it is started on its own (OpenSpec change `agents-shared-process`,
/// decision 10).
pub const RETRIED_ALONE: &str =
    "the agent couldn't start another conversation in its shared process; it was started on its own";

/// The notice a fresh log's shown replay starts with.
pub const REPLAY_SHOWN: &str =
    "this continues an earlier conversation; what follows is the agent's replay of it";

/// The notice a fresh log gets when the agent could only resume.
pub const NOT_REPLAYED: &str =
    "conversation continued; the agent doesn't replay its earlier messages, so they aren't shown";

/// The failure when the continued agent offers neither way to continue.
pub const CANT_CONTINUE: &str =
    "the agent can't continue conversations: it offers neither session/load nor session/resume";

/// How a conversation was opened, which says whether the session's
/// starting values are set (OpenSpec change `agents-option-defaults`,
/// decision 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Opened {
    /// By `session/new`: they are.
    New,
    /// By `session/resume` or `session/load`: they aren't.
    Continued,
}

/// A turn's end.
pub(super) enum Ending {
    Stop(StopReason),
    Failed(String),
    /// The agent answered the prompt with a JSON-RPC error, in its words.
    Error(String),
    /// The agent refused the prompt at a usage limit, with its message and
    /// the limit it named (OpenSpec change `agents-quota-status`, decision
    /// 5).
    Refused(String, LimitHit),
}

impl Ending {
    /// Whether the agent ended the turn when it was done with it, by its
    /// own word: nobody stopped it, and it didn't fail.
    pub(super) fn by_itself(&self) -> bool {
        match self {
            Self::Stop(
                StopReason::EndTurn
                | StopReason::MaxTokens
                | StopReason::MaxTurnRequests
                | StopReason::Refusal
                | StopReason::Other { .. },
            ) => true,
            Self::Stop(StopReason::Cancelled) | Self::Failed(_) | Self::Error(_) | Self::Refused(..) => false,
        }
    }

    pub(super) fn state(&self) -> TurnState {
        match self {
            Self::Stop(stop) => TurnState::Ended { stop: stop.clone() },
            Self::Failed(message) | Self::Error(message) => TurnState::failed(message.clone()),
            Self::Refused(message, limit) => TurnState::Failed {
                message: message.clone(),
                limit: Some(limit.clone()),
            },
        }
    }
}

/// Whether the agent process whose requests are closed still runs
/// (`Step::close_process`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Closing {
    /// It is gone or hung up: nothing more can be written to it.
    Gone,
    /// It runs on, but this session can no longer serve it (`fail`).
    LeftRunning,
}

impl Step<'_> {
    // --- holder events --------------------------------------------------

    /// The session's agent process answered its greeting (OpenSpec change
    /// `agents-shared-process`, decision 5): with what `initialize`
    /// answered, the session goes on as that answer leads; with the failed
    /// greeting's words, its start is refused. Only a session waiting for
    /// its process takes it.
    pub(super) fn joined(&mut self, greeted: Result<&Greeted, &str>) {
        let Phase::Spawning { start } = &self.s.phase else {
            return;
        };
        let start = start.clone();
        match greeted {
            Ok(greeted) => self.speaking(greeted, start),
            Err(message) => self.refuse(message.to_owned()),
        }
    }

    pub(super) fn exited(&mut self, code: Option<i32>, stderr: &[u8]) {
        let stderr = bound(clean(&String::from_utf8_lossy(stderr)));
        self.end(Phase::Exited, AgentState::Exited { code, stderr });
    }

    pub(super) fn lost(&mut self, message: &str) {
        self.end(
            Phase::Lost,
            AgentState::Lost {
                message: bound(clean(message)),
            },
        );
    }

    /// The agent's process ended (`phase` says how): its waiting permission
    /// requests are recorded cancelled, a waiting prompt is held, a running
    /// turn fails, and the agent takes `state`. After a refused start the
    /// failure stays the agent's state, and an exit's stderr is a notice.
    /// Nothing more happens once it has ended.
    fn end(&mut self, phase: Phase, state: AgentState) {
        if self.ended() {
            return;
        }
        // A clear's failed restart refused with no failed state: its exit
        // is an exit (`agents-clear-rename`, decision 3).
        let refused = self.s.phase == Phase::Refused
            && matches!(self.s.transcript.agent(), AgentState::Failed { .. });
        self.s.pending_clear = false;
        let lost = phase == Phase::Lost;
        self.s.phase = phase;
        self.clear_lists();
        // A login out when the agent ended is never answered, nor is a
        // list, whose client is told.
        let why = if lost { Refused::Lost } else { Refused::Exited };
        self.close_process(why.to_string(), Closing::Gone);
        if refused {
            // Decision 4: the version message stays the last agent state.
            match &state {
                AgentState::Exited { stderr, .. } if !stderr.trim().is_empty() => {
                    let text = format!("the agent's standard error:\n{stderr}");
                    self.notice(NoticeLevel::Warning, NoticeWeight::Normal, text);
                }
                AgentState::Exited { .. }
                | AgentState::Lost { .. }
                | AgentState::Starting { .. }
                | AgentState::Ready { .. }
                | AgentState::LoginRequired { .. }
                | AgentState::LoggingIn { .. }
                | AgentState::Failed { .. }
                | AgentState::Choosing { .. } => {}
            }
        } else {
            self.hold_unsent(HoldReason::AgentStopped);
            if self.running() {
                self.s.process.run = None;
                self.turn(TurnState::failed("the agent exited"));
            }
            self.agent(state);
        }
        self.mark(Moment::Stopped);
    }

    /// `AGENT_RESTART` (decision 4): an ended agent whose conversation can
    /// be continued is spawned again into this log. The old agent's
    /// requests are dead with it, its stdout's line is gone (the new
    /// agent's holder session counts from 0), and the request ids go on.
    /// No checkpoint: the session has no holder until the spawn is placed,
    /// and the new process's connection sends `initialize` before
    /// [`Input::Joined`].
    pub(super) fn restart(&mut self) -> Result<(), Refused> {
        match &self.s.phase {
            Phase::LoginRequired(login) => {
                let login = login.clone();
                return self.restart_for_login(login);
            }
            Phase::Restarting { start, .. } => {
                let start = start.clone();
                self.respawn(start);
                return Ok(());
            }
            Phase::Spawning { .. }
            | Phase::Creating { .. }
            | Phase::Resuming { .. }
            | Phase::Loading { .. }
            | Phase::Applying { .. }
            | Phase::Ready { .. }
            | Phase::Choosing { .. }
            | Phase::LoggingIn { .. }
            | Phase::Refused
            | Phase::Broken
            | Phase::Exited
            | Phase::Lost => {}
        }
        if !self.ended() {
            return Err(Refused::NotEnded);
        }
        if !self.s.continuable() {
            return Err(Refused::CannotContinue);
        }
        let Some(conversation) = self.s.transcript.conversation().cloned() else {
            return Err(Refused::CannotContinue);
        };
        self.respawn(Start::Continue {
            conversation,
            log: Log::Kept,
            origin: ContinueOrigin::Named,
        });
        self.notice(NoticeLevel::Info, NoticeWeight::Normal, RESTARTED.to_owned());
        self.agent(AgentState::starting());
        Ok(())
    }

    /// The agent is to be spawned again with `start`: the old agent's
    /// requests are dead with it, its stdout's line is gone (the new
    /// agent's holder session counts from 0), and the request ids go on.
    pub(super) fn respawn(&mut self, start: Start) {
        // Normally a no-op: `end` or `restart_for_login` closed the old
        // process. No path resets `Rpc` without closing it.
        self.close_process(Refused::Restarted.to_string(), Closing::Gone);
        // The old agent's calls and terminals are gone with it; their
        // entries and text stay, before the new process's tool epoch.
        self.s.process = Process::starting_at(self.s.transcript.next_id());
        self.s.phase = Phase::Spawning { start };
        // What the old one said has no bearing on a call of the new one.
        self.forget_heard_calls();
    }

    /// `AGENT_RESTART` while the agent needs a login (`agents-login`
    /// decision 8, after a terminal login): the running agent is hung up,
    /// and the start it is to make again is kept. A start's demand makes
    /// that start again (`session/new`, or the continue); a prompt's takes
    /// up its ACP session as a kept log's continue, refused when the agent
    /// offered no way to continue it. The log, the slot and the methods
    /// stay; the agent is starting from here on.
    fn restart_for_login(&mut self, login: Login) -> Result<(), Refused> {
        let start = match login.then {
            // The old conversation ends with the process hung up: nothing
            // is left to close (`agents-clear-rename`, decision 3).
            AfterLogin::Start(Start::Clear(clearing)) => Start::Clear(Clearing {
                via: Via::Restart,
                ..clearing
            }),
            AfterLogin::Start(start) => start,
            AfterLogin::Ready { session } => {
                if !login.greeting.continuation.continuable() {
                    return Err(Refused::CannotContinue);
                }
                Start::Continue {
                    conversation: Conversation {
                        id: session,
                        cwd: self.s.cwd.clone(),
                        continuation: login.greeting.continuation,
                        // `ready` takes the title, usage and details from
                        // the log.
                        title: None,
                        usage: None,
                        retitle: false,
                        fork: false,
                        details: Box::default(),
                    },
                    log: Log::Kept,
                    origin: ContinueOrigin::Named,
                }
            }
        };
        // A clear's start starts at once with the clear's restart, as its
        // fallback does.
        let restart = match start {
            Start::Clear(_) => Restart::Clear,
            Start::New | Start::Continue { .. } | Start::Choose => Restart::Login,
        };
        self.s.phase = Phase::Restarting { start, restart };
        // The turn is already failed (`prompt_needs_login`), or there is
        // none (a start's demand): nothing to unblock.
        self.close_process(Refused::Restarted.to_string(), Closing::Gone);
        self.clear_lists();
        self.notice(NoticeLevel::Info, NoticeWeight::Normal, RESTARTED_AFTER_LOGIN.to_owned());
        self.agent(AgentState::starting());
        self.out.release = Some(Release::Restart(restart));
        Ok(())
    }

    /// The start failed (decision 4): the agent fails with `message`, is
    /// sent nothing more and is hung up.
    ///
    /// An agent started again for a clear (`agents-clear-rename`, decision
    /// 3) fails with the log uncut: the failure is an error notice instead,
    /// and the agent's exit leaves it exited, so the conversation it was to
    /// clear can be continued.
    pub(super) fn refuse(&mut self, message: String) {
        let clearing = clear::clearing(&self.s.phase);
        self.s.phase = Phase::Refused;
        self.close_process(message.clone(), Closing::Gone);
        // A permission asked during a muted load left the turn blocked.
        self.unblock();
        self.clear_lists();
        self.hold_unsent(HoldReason::AgentStopped);
        if clearing {
            self.notice(NoticeLevel::Error, NoticeWeight::Normal, clear::not_cleared_notice(&message));
        } else {
            self.agent(AgentState::Failed {
                message: bound(message),
            });
        }
        self.out.release = Some(Release::End);
        self.mark(Moment::Stopped);
    }

    /// This session is done with its agent process (OpenSpec change
    /// `agents-process-lifecycle`, decision 1): a list out to it is
    /// answered `why`, every request awaited is forgotten, and each
    /// permission request waiting is recorded `cancelled`, and answered so
    /// too when the process runs on. Its commands are ended, their waiting
    /// requests answered only when it runs on. The ids keep counting. The
    /// turn is each caller's to decide.
    fn close_process(&mut self, why: String, closing: Closing) {
        // No start of it takes files any more (`agents-mcp-server`,
        // decision 4).
        self.s.tools.closed();
        // A rewind, fork, archive or rename out is answered with why
        // (`agents-air-session-management`).
        for req in self.s.rpc.forget_managed() {
            self.out.managed.push(super::Managed {
                req,
                result: Err(why.clone()),
            });
        }
        self.drop_list(why);
        // A message given to its turn is never answered about (OpenSpec
        // change `agents-prompt-ghost-text-send-now`, decision 6).
        self.steer_unanswered(match closing {
            Closing::Gone => super::send_now::Unanswered::Stopped,
            Closing::LeftRunning => super::send_now::Unanswered::HandlingFailed,
        });
        // Its commands end with it (`agents-client-terminals` decision 5).
        self.end_terminals(match closing {
            Closing::Gone => false,
            Closing::LeftRunning => true,
        });
        for cancelled in self.s.rpc.close() {
            let _moment = self.record_cancelled(cancelled.entry, cancelled.ask, QuestionOutcome::Cancelled);
            match closing {
                Closing::Gone => {}
                Closing::LeftRunning => self.out.stdin.extend(cancelled.answer),
            }
        }
        // So do its subagents' requests, its subagents and its tasks
        // (`agents-air-background-work`, decisions 4, 7 and 8).
        self.cancel_children_waiting(match closing {
            Closing::Gone => false,
            Closing::LeftRunning => true,
        });
        self.disconnect_children();
        // Its own turn ends with it (`agents-form-elicitation`, decision
        // 14), and its Remote Control (`agents-remote-control`, decision 3).
        self.end_agent_turn();
        self.forget_remote();
    }

    /// The core's handling failed (decision 13): the agent fails, a waiting
    /// prompt is held, and the agent is left running.
    pub(super) fn fail(&mut self, reason: &str) {
        self.fault = None;
        if self.ended() {
            return;
        }
        // The agent runs on, and a request of its could never get a choice
        // now: it is answered `cancelled` (`process R19`).
        self.close_process(
            "the terminal server's ACP handling failed".to_owned(),
            Closing::LeftRunning,
        );
        self.s.phase = Phase::Broken;
        self.clear_lists();
        self.s.process.run = None;
        self.hold_unsent(HoldReason::AgentStopped);
        if self.running() {
            self.turn(TurnState::failed("ACP handling failed"));
        }
        self.agent(AgentState::Failed {
            message: bound(format!("ACP handling failed: {}", clean(reason))),
        });
        self.mark(Moment::Stopped);
    }

    /// The directories a session's start names beside its own (OpenSpec
    /// change `agents-prompt-context`, decision 6, by its conservative
    /// reading until task 1.1's captures say which agents need it): the
    /// store's, for every agent that takes more directories.
    fn directories(&self) -> Vec<String> {
        match self.s.store.dir() {
            Some(dir) if self.s.directories => vec![dir],
            Some(_) | None => Vec::new(),
        }
    }

    /// The process's greeting, as the session reads it: the version it
    /// speaks, what it offers, and its name, then the start.
    fn speaking(&mut self, greeted: &Greeted, start: Start) {
        self.s.rpc.speak(greeted.dialect);
        // Another process than the last, whose login says nothing of this
        // one's (`agents-billing-plan`, decision 1).
        self.s.login = None;
        let initialized = &greeted.initialized;
        // Whose files are read is the agent's own name's
        // (`agents-usage-codex`, decision 2), not its readable one.
        self.s.files_source = initialized.agent.as_ref().and_then(|agent| Source::of(&agent.name));
        // The ledger's agent is the name too, its title beside it
        // (`agents-usage-ledger`, decision 3): empty when none, each cut as
        // the ledger keeps it.
        self.s.usage.agent = initialized.agent.as_ref().map_or_else(String::new, |agent| bounded(&agent.name));
        self.s.usage.title = initialized
            .agent
            .as_ref()
            .and_then(|agent| agent.title.as_deref())
            .map(bounded)
            .filter(|title| !title.trim().is_empty());
        let (name, version) = initialized.agent.as_ref().map_or((None, None), |agent| {
            (Some(agent_name(agent)), Some(bound(clean(&agent.version))))
        });
        let greeting = Greeting {
            name,
            version,
            continuation: initialized.continuation,
            retitle: initialized.retitle,
            steering: initialized.steering,
        };
        self.s.lists = initialized.lists;
        self.s.prompts = initialized.prompts;
        self.s.directories = initialized.directories;
        self.s.closes = initialized.closes;
        self.s.air = initialized.air;
        self.s.forks = initialized.forks;
        self.s.instructions = Instructions::offered(initialized.instructions);
        self.keep_methods(greeted.methods.clone());
        self.start(start, greeting);
    }

    /// After `initialize`: `session/new` for a new conversation, else
    /// `session/resume` or `session/load` by decision 2's table (a shown
    /// replay's notice first), or a refusal when neither is offered. No
    /// continue falls back to `session/new`.
    pub(super) fn start(&mut self, start: Start, greeting: Greeting) {
        self.s.instructions = self.s.instructions.afresh();
        self.send_start(start, greeting);
    }

    /// [`start`](Self::start)'s request, with Brindle's instructions as the
    /// session has them (`agents-brindle-instructions`, decision 2).
    pub(super) fn send_start(&mut self, start: Start, greeting: Greeting) {
        let directories = self.directories();
        let instructions = instructions::compose(self.s.instructions);
        // How the session comes to run its conversation, for the ledger
        // (`agents-usage-ledger`, decision 5): a continue's first figures
        // may have been counted before.
        self.s.usage.origin = match &start {
            Start::New | Start::Clear(_) => Origin::New,
            Start::Continue { .. } => Origin::Continued,
            Start::Choose => self.s.usage.origin,
        };
        let (conversation, log, origin) = match start {
            Start::New => {
                let server = self.tool_server();
                let line =
                    self.s.rpc.new_session(&self.s.cwd, &directories, self.s.suggestions, server.as_ref(), instructions);
                self.out.instructions = instructions.map(instructions::given_line);
                self.agent(AgentState::starting_in(StartStage::Opening));
                self.s.phase = Phase::Creating {
                    greeting,
                    clearing: None,
                };
                self.out.stdin.extend(line);
                self.mark(Moment::BeforeRequest);
                return;
            }
            // In the cleared conversation's directory (`agents-clear-rename`,
            // decision 3).
            Start::Clear(clearing) => {
                let cwd = self
                    .s
                    .transcript
                    .conversation()
                    .map_or_else(|| self.s.cwd.clone(), |conversation| conversation.cwd.clone());
                let server = self.tool_server();
                let line = self.s.rpc.new_session(&cwd, &directories, self.s.suggestions, server.as_ref(), instructions);
                self.out.instructions = instructions.map(instructions::given_line);
                self.agent(AgentState::starting_in(StartStage::Opening));
                self.s.phase = Phase::Creating {
                    greeting,
                    clearing: Some(clearing),
                };
                self.out.stdin.extend(line);
                self.mark(Moment::BeforeRequest);
                return;
            }
            Start::Continue {
                conversation,
                log,
                origin,
            } => (conversation, log, origin),
            Start::Choose => return self.wait_for_choice(greeting, None),
        };
        let line = match choose(log, greeting.continuation) {
            Choice::Resume => {
                self.agent(AgentState::starting_in(StartStage::Continuing));
                let server = self.tool_server();
                let line = self.s.rpc.resume(
                    &conversation.id,
                    &conversation.cwd,
                    &directories,
                    self.s.suggestions,
                    server.as_ref(),
                    instructions,
                );
                self.s.phase = Phase::Resuming {
                    greeting,
                    conversation: conversation.id,
                    log,
                    origin,
                };
                line
            }
            Choice::Load { replay } => {
                // A load tried again without the instructions has its notice.
                if replay == Replay::Shown && self.s.instructions != Instructions::LeftOut {
                    self.notice(NoticeLevel::Info, NoticeWeight::Normal, REPLAY_SHOWN.to_owned());
                }
                self.agent(AgentState::starting_in(StartStage::Continuing));
                let server = self.tool_server();
                let line = self.s.rpc.load(
                    &conversation.id,
                    &conversation.cwd,
                    &directories,
                    self.s.suggestions,
                    server.as_ref(),
                    instructions,
                );
                self.s.phase = Phase::Loading {
                    greeting,
                    conversation: conversation.id,
                    replay,
                    end: ReplayEnd::Open,
                    origin,
                };
                line
            }
            Choice::Neither => return self.continue_refused(origin, greeting, CANT_CONTINUE.to_owned()),
        };
        self.out.instructions = instructions.map(instructions::given_line);
        self.out.stdin.extend(line);
        self.mark(Moment::BeforeRequest);
    }

    /// A continue the agent refused, or one it offers no way to make: a
    /// chosen one returns to choosing with the reason (`agents-session-list`
    /// decision 11, flag 5), a named one fails the agent.
    fn continue_refused(&mut self, origin: ContinueOrigin, greeting: Greeting, message: String) {
        match origin {
            ContinueOrigin::Chosen => self.wait_for_choice(greeting, Some(message)),
            ContinueOrigin::Named => self.refuse(message),
        }
    }

    /// The agent waits for a choice (`agents-session-list` decision 1):
    /// after `initialize`, after a login that interrupted a list, or after
    /// the agent refused the conversation chosen, with its `message`.
    fn wait_for_choice(&mut self, greeting: Greeting, message: Option<String>) {
        self.s.tools.not_opened();
        self.s.phase = Phase::Choosing { greeting };
        self.agent(AgentState::Choosing {
            message: message.map(bound),
        });
        self.mark(Moment::Started);
    }

    /// `AGENT_CHOOSE` (decision 1): in [`Phase::Choosing`] only, a
    /// conversation continues as a fresh log's does, by what the agent
    /// offers, or a new one starts.
    pub(super) fn choose_conversation(
        &mut self,
        conversation: Option<String>,
        suggestions: Suggestions,
        kept: Vec<KeptValue>,
    ) -> Result<(), Refused> {
        let Phase::Choosing { greeting } = &self.s.phase else {
            return Err(Refused::NotChoosing);
        };
        let greeting = greeting.clone();
        // A refused choice changes nothing; an accepted one starts as it
        // says (`agents-air-extensions`, decision 8), with the values it
        // brings (`agents-option-restore-fresh`, decisions 4 and 7).
        if let Some(id) = conversation.as_ref().filter(|id| id.len() > MAX_LISTED_ID) {
            return Err(Refused::TooLongToList {
                what: "conversation id",
                len: id.len(),
            });
        }
        if !kept.is_empty() && conversation.is_none() {
            return Err(Refused::KeptWithoutConversation);
        }
        if let Some(why) = brought_refusal(&kept) {
            return Err(Refused::KeptTooLarge { why });
        }
        self.s.suggestions = suggestions;
        let start = match conversation {
            Some(id) => {
                // Bringing nothing leaves what the session kept.
                if !kept.is_empty() {
                    self.s.brought = Some(id.clone());
                    self.s.kept = kept;
                }
                Start::Continue {
                    conversation: Conversation {
                        id,
                        cwd: self.s.cwd.clone(),
                        continuation: greeting.continuation,
                        title: None,
                        usage: None,
                        retitle: false,
                        fork: false,
                        details: Box::default(),
                    },
                    log: Log::Fresh,
                    origin: ContinueOrigin::Chosen,
                }
            }
            None => Start::New,
        };
        self.start(start, greeting);
        Ok(())
    }

    pub(super) fn created(&mut self, result: Answer<'_>) {
        let Phase::Creating { greeting, clearing } = &self.s.phase else {
            return;
        };
        let (greeting, clearing) = (greeting.clone(), clearing.clone());
        match result {
            Answer::Unread(unread) => self.not_created(
                clearing,
                greeting,
                format!("the agent couldn't start a session: its answer to session/new {}", unread.cause()),
            ),
            Answer::Result(result) => match self.s.rpc.dialect().new_session_result(result) {
                // Every later request sends the id back, and the
                // conversation names it: one past `MAX_SESSION_ID` can't be
                // cut, so the start fails (`agents-event-bounds` decision 3).
                Ok(created) if created.session_id.is_empty()
                    || created.session_id.len() > MAX_SESSION_ID
                    || created.session_id.chars().any(char::is_control) =>
                {
                    self.not_created(
                        clearing,
                        greeting,
                        "the agent's session id is longer than 1 KiB, or isn't one Brindle can send back"
                            .to_owned(),
                    );
                }
                Ok(created) => match clearing {
                    None => self.ready(
                        created.session_id,
                        greeting,
                        None,
                        created.offered,
                        Opened::New,
                    ),
                    Some(clearing) => {
                        self.cleared_into(created.session_id, greeting, created.offered, clearing);
                    }
                },
                Err(_) => self.not_created(
                    clearing,
                    greeting,
                    "the agent's answer to session/new isn't one Brindle can read".to_owned(),
                ),
            },
            Answer::Error(error) if self.s.rpc.dialect().failure(error) == Failure::AuthRequired => {
                let start = clearing.map_or(Start::New, Start::Clear);
                self.login_required(error, greeting, AfterLogin::Start(start));
            }
            // The text may be why (`agents-brindle-instructions`, decision
            // 3).
            Answer::Error(error) if self.may_leave_instructions_out(error) => {
                self.start_without_instructions(clearing.map_or(Start::New, Start::Clear), greeting, error);
            }
            // A joiner the agent refuses runs alone (`agents-shared-process`,
            // decision 10).
            Answer::Error(_) if clearing.is_none() && self.may_retry_alone() => self.retry_alone(Start::New),
            Answer::Error(error) => self.not_created(
                clearing,
                greeting,
                format!("the agent couldn't start a session: {}", clean(&error.message)),
            ),
        }
    }

    /// Whether a start refused with anything but a login's demand is
    /// retried in a process of its own (OpenSpec change
    /// `agents-shared-process`, decision 10): when other sessions share its
    /// process, once.
    fn may_retry_alone(&self) -> bool {
        // The retry's process is exclusive, so no other session shares it
        // and a second refusal there fails the start.
        self.s.others
    }

    /// Lets the shared process go to start `start` again in one of its own,
    /// with [`RETRIED_ALONE`] (decision 10), as a clear's fallback does
    /// (`agents-clear-rename`, decision 3).
    fn retry_alone(&mut self, start: Start) {
        self.notice(NoticeLevel::Info, NoticeWeight::Normal, RETRIED_ALONE.to_owned());
        self.s.phase = Phase::Restarting {
            start,
            restart: Restart::Alone,
        };
        self.close_process(Refused::Restarted.to_string(), Closing::Gone);
        self.clear_lists();
        self.agent(AgentState::starting());
        self.out.release = Some(Release::Restart(Restart::Alone));
        self.mark(Moment::Stopped);
    }

    /// `session/new` failed with `message`: a start fails; a clear on the
    /// running agent falls back to starting it again for the new
    /// conversation (`agents-clear-rename`, decision 3), and one on an agent
    /// started again fails as its start, the log uncut.
    fn not_created(&mut self, clearing: Option<Clearing>, greeting: Greeting, message: String) {
        match clearing {
            Some(clearing) if clearing.via == Via::Session => {
                let name = greeting.name.clone().unwrap_or_else(|| "The agent".to_owned());
                let why = message
                    .strip_prefix("the agent couldn't start a session: ")
                    .unwrap_or(&message)
                    .to_owned();
                let notice = clear::restarted_notice(&name, &why);
                self.notice(NoticeLevel::Info, NoticeWeight::Normal, notice.clone());
                self.s.phase = Phase::Restarting {
                    start: Start::Clear(Clearing {
                        via: Via::Restart,
                        notice: Some(notice),
                        ..clearing
                    }),
                    restart: Restart::Clear,
                };
                self.close_process(Refused::Restarted.to_string(), Closing::Gone);
                self.clear_lists();
                self.agent(AgentState::starting());
                self.out.release = Some(Release::Restart(Restart::Clear));
                self.mark(Moment::Stopped);
            }
            Some(_) | None => self.refuse(message),
        }
    }

    /// `session/resume`'s or `session/load`'s answer (decision 4 of
    /// `agents-session-recovery`): the conversation continues in the same
    /// ACP session, with the notice its way calls for; `-32000` needs a
    /// login; any other error, or an answer Brindle can't read, fails it.
    pub(super) fn continued(&mut self, result: Answer<'_>) {
        let (greeting, conversation, log, origin, notice, how) = match &self.s.phase {
            Phase::Resuming {
                greeting,
                conversation,
                log,
                origin,
            } => {
                let notice = match log {
                    Log::Kept => None,
                    Log::Fresh => Some((NoticeLevel::Warning, NOT_REPLAYED.to_owned())),
                };
                (greeting, conversation, *log, *origin, notice, Continued::Resume)
            }
            Phase::Loading {
                greeting,
                conversation,
                replay,
                origin,
                ..
            } => {
                let (notice, log) = match replay {
                    Replay::Muted { updates } => {
                        (Some((NoticeLevel::Info, muted_notice(*updates))), Log::Kept)
                    }
                    Replay::Shown => (None, Log::Fresh),
                };
                (greeting, conversation, log, *origin, notice, Continued::Load)
            }
            Phase::Spawning { .. }
            | Phase::Creating { .. }
            | Phase::Applying { .. }
            | Phase::Ready { .. }
            | Phase::Choosing { .. }
            | Phase::LoginRequired(_)
            | Phase::LoggingIn { .. }
            | Phase::Restarting { .. }
            | Phase::Refused
            | Phase::Broken
            | Phase::Exited
            | Phase::Lost => return,
        };
        let (greeting, conversation) = (greeting.clone(), conversation.clone());
        // The same continue once more (the session's directory is the
        // conversation's).
        let again = |id: String, cwd: String| Start::Continue {
            conversation: Conversation {
                id,
                cwd,
                continuation: greeting.continuation,
                // `ready` takes the title, usage and details from the log.
                title: None,
                usage: None,
                retitle: false,
                fork: false,
                details: Box::default(),
            },
            log,
            // A login interrupts a choice and doesn't replace it.
            origin,
        };
        let offered = match result {
            Answer::Result(result) => self.s.rpc.dialect().continued_result(how, result).ok(),
            Answer::Unread(unread) => {
                let method = self.s.rpc.dialect().continue_method(how);
                let message = format!(
                    "the agent couldn't continue the conversation: its answer to {method} {}",
                    unread.cause()
                );
                return self.continue_refused(origin, greeting, message);
            }
            // After a login the same continue is sent again.
            Answer::Error(error) if self.s.rpc.dialect().failure(error) == Failure::AuthRequired => {
                let start = again(conversation, self.s.cwd.clone());
                return self.login_required(error, greeting, AfterLogin::Start(start));
            }
            // The text may be why (`agents-brindle-instructions`, decision
            // 3).
            Answer::Error(error) if self.may_leave_instructions_out(error) => {
                let start = again(conversation, self.s.cwd.clone());
                return self.start_without_instructions(start, greeting, error);
            }
            // A joiner the agent refuses runs alone (`agents-shared-process`,
            // decision 10): the same continue, in a process of its own.
            Answer::Error(_) if self.may_retry_alone() => {
                return self.retry_alone(again(conversation, self.s.cwd.clone()));
            }
            Answer::Error(error) => {
                // With the error's details: codex-acp says there why an
                // archived conversation won't load (OpenSpec change
                // `agents-air-session-management`, decision 11).
                let message = format!(
                    "the agent couldn't continue the conversation: {}",
                    super::failures::error_words(error)
                );
                return self.continue_refused(origin, greeting, message);
            }
        };
        let Some(offered) = offered else {
            let method = self.s.rpc.dialect().continue_method(how);
            let message = format!(
                "the agent couldn't continue the conversation: its answer to {method} isn't one Brindle can read"
            );
            return self.continue_refused(origin, greeting, message);
        };
        // The replay's last chunk is no run a live chunk extends.
        self.s.process.run = None;
        self.ready(conversation, greeting, notice, offered, Opened::Continued);
    }

    /// The conversation in ACP session `session` is open: the
    /// conversation, then the options its start `offered` (`agents-commands`,
    /// decision 12) with any mode notice, then `notice` when there is one;
    /// then a new conversation's starting values are set
    /// (`agents-option-defaults`), and the agent is ready once they are.
    /// A continue spends them unset (decision 6), and sets back the
    /// conversation's kept values instead (`agents-option-restore`,
    /// decision 1), offering the answer's options with no mode notice
    /// until they are (decision 9).
    fn ready(
        &mut self,
        session: String,
        greeting: Greeting,
        notice: Option<(NoticeLevel, String)>,
        offered: Offered,
        opened: Opened,
    ) {
        self.s.tools.opened();
        let restores = match opened {
            Opened::New => {
                // The kept values are the new conversation's from here on.
                self.s.kept.clear();
                self.s.restoring.clear();
                self.s.brought = None;
                false
            }
            Opened::Continued => {
                self.s.starting.clear();
                self.restores(&session)
            }
        };
        // The same ACP session keeps its title, usage and details (a
        // login's restart, a continue by resume or load); a new one has
        // none yet (`agents-session-info` decisions 3 and 14).
        let (title, usage, mut details) = self
            .s
            .transcript
            .conversation()
            .filter(|conversation| conversation.id == session)
            .map_or_else(Default::default, |conversation| {
                (conversation.title.clone(), conversation.usage, conversation.details.clone())
            });
        // The agent's quota is the account's, whichever conversation
        // (`agents-quota-status`, decision 8).
        details.quota = self.opening_quota();
        // The login is its process's (`agents-billing-plan`, decision 1):
        // one the log's conversation held from an ended process goes.
        details.login = self.s.login.clone();
        // The plans are the conversation's too (`agents-plans` decisions 11
        // and 12): a new conversation, or a continue into another than the
        // log's, has none yet. A continue into a fresh log keeps what its
        // load's replay brought.
        let same = self.s.transcript.conversation().map(|conversation| conversation.id == session);
        let other_conversation = match opened {
            Opened::New => same != Some(true),
            Opened::Continued => same == Some(false),
        };
        // A load's replay is over once it is answered: its muted
        // subagents' ids name nothing any more (`agents-air-background-work`).
        self.s.children.replay_over();
        if other_conversation {
            self.drop_plans();
            // So are its subagents (`agents-air-background-work`).
            self.forget_children();
            // The old conversation's message ids and cursors aren't this
            // one's (`agents-air-session-management`, decision 3).
            self.s.anchors.clear();
        }
        self.emit(Event::Conversation {
            conversation: Conversation {
                id: session.clone(),
                cwd: self.s.cwd.clone(),
                continuation: greeting.continuation,
                title,
                usage,
                retitle: greeting.retitle,
                // `Initialized.forks` (`agents-air-session-management`,
                // decision 5).
                fork: self.s.forks,
                details,
            },
        });
        // The start's options are the ones that stand, whole; a mode is
        // compared with the one last in effect, once any kept values are
        // set back.
        let compare = if restores { Compare::None } else { Compare::Kept };
        self.offer_options(offered, compare);
        if let Some((level, text)) = notice {
            self.notice(level, NoticeWeight::Normal, text);
        }
        self.say_instructions_left_out();
        match opened {
            Opened::New => self.apply_starting(session, greeting),
            Opened::Continued if restores => {
                self.s.restoring = self.s.kept.clone();
                self.apply_restoring(session, greeting);
            }
            Opened::Continued => self.become_ready(session, greeting),
        }
    }

    /// The agent takes prompts in ACP session `session`.
    /// The one door to ready (OpenSpec change `agents-fast-start`,
    /// decision 2): a prompt the server queued while the agent started
    /// goes out now, as one queued during a turn goes out when it ends. A
    /// held prompt stays held.
    pub(super) fn become_ready(&mut self, session: String, greeting: Greeting) {
        // Brought values are set back or said by now, and the kept values
        // are the conversation's as this session takes it
        // (`agents-option-restore-fresh`, decision 4).
        self.s.brought = None;
        self.s.phase = Phase::Ready { session };
        self.agent(AgentState::Ready {
            name: greeting.name,
            version: greeting.version,
            steering: greeting.steering,
        });
        self.say_tools_missing();
        self.mark(Moment::Started);
        // A continued conversation shows its limits before its first
        // prompt (`agents-usage-codex`, decision 4).
        self.ask_read();
        // Not beside a turn of the agent's own that began meanwhile, whose
        // end would then count as the prompt's (OpenSpec change
        // `agents-stop-own-turn`, decision 4): that end sends it.
        self.send_waiting();
    }

    /// What `initialize` said, as the log has it once the agent is ready:
    /// its name and version, whether it takes steering, and what its
    /// conversation offers.
    pub(super) fn greeting_now(&self) -> Greeting {
        let (name, version, steering) = match self.s.transcript.agent() {
            AgentState::Ready { name, version, steering } => (name.clone(), version.clone(), *steering),
            AgentState::Starting { .. }
            | AgentState::LoginRequired { .. }
            | AgentState::LoggingIn { .. }
            | AgentState::Failed { .. }
            | AgentState::Exited { .. }
            | AgentState::Lost { .. }
            | AgentState::Choosing { .. } => (None, None, false),
        };
        let (continuation, retitle) = self
            .s
            .transcript
            .conversation()
            .map_or((Continuation::Neither, false), |conversation| {
                (conversation.continuation, conversation.retitle)
            });
        Greeting {
            name,
            version,
            continuation,
            retitle,
            steering,
        }
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{self, json};
    use brindle_transcript::{Activity, PermissionOutcome};

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    // --- the start sequence (decision 4) --------------------------------

    #[test]
    fn spawning_greets_the_process_for_version_1_advertising_auth_terminal_and_boolean_options() {
        let mut agent = Agent::new();
        // The connection's `initialize`, which the harness stands in for.
        let out = agent.spawned();
        assert_eq!(
            out.stdin,
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":1,\"clientCapabilities\":{\"auth\":{\"terminal\":true},\"session\":{\"configOptions\":{\"boolean\":{}},\"compaction\":{},\"promptSuggestions\":{},\"cursors\":{},\"notices\":{}},\"plan\":{},\"elicitation\":{\"form\":{}},\"_meta\":{\"jetbrains\":{\"air\":{\"version\":1,\"capabilities\":[\"diffPatch\",\"sessionFailure\",\"recommendedValue\",\"loadReplayEnd\",\"planContentDelta\",\"sessionIndex\",\"sessionRewind\",\"asyncTasks\",\"nativeSubagentSessions\",\"backgroundSubagents\"]}}}},\"clientInfo\":{\"name\":\"brindle\",\"version\":\"0.3.0\"}}}\n"
        );
        // The session waits for the greeting's answer, which is no request
        // of its own.
        assert_eq!(*agent.s.phase(), Phase::Spawning { start: Start::New });
        assert!(agent.s.joining());
        assert!(agent.s.rpc().outgoing().is_empty());
    }

    /// `Input::Joined` (OpenSpec change `agents-shared-process`, decision
    /// 5): a session waiting for its process starts once it is greeted, and
    /// one past that ignores it; a failed greeting refuses the start with
    /// its words, releasing the process as `End`.
    #[test]
    fn joining_a_greeted_process_starts_and_a_failed_greeting_refuses() {
        let greeted = crate::acp::share::Greeted::read(Answer::Result(json!({"protocolVersion": 1})))
            .unwrap_or_else(|message| panic!("{message}"));
        let mut agent = Agent::new();
        let out = agent.step(Input::Joined { greeted: Ok(&greeted) });
        assert_eq!(agent.sent_methods(), ["session/new"]);
        assert_eq!(out.release, None);
        assert!(matches!(agent.s.phase(), Phase::Creating { .. }));
        // Joined again: nothing.
        let again = agent.step(Input::Joined { greeted: Ok(&greeted) });
        assert!(again.stdin.is_empty() && again.events.is_empty());

        let mut refused = Agent::new();
        let out = refused.step(Input::Joined {
            greeted: Err("the agent speaks ACP version 2; Brindle speaks 1"),
        });
        assert_eq!(out.release, Some(Release::End));
        assert_eq!(*refused.s.phase(), Phase::Refused);
        assert!(matches!(
            refused.s.transcript.agent(),
            AgentState::Failed { message } if message == "the agent speaks ACP version 2; Brindle speaks 1"
        ));
        assert!(refused.sent.is_empty());
    }

    #[test]
    fn an_answered_initialize_sends_session_new_in_the_absolute_directory() {
        let mut agent = Agent::new();
        agent.spawned();
        let out = agent.feed(&result(1, json!({"protocolVersion": 1})));
        assert_eq!(
            out.stdin,
            b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"session/new\",\"params\":{\"cwd\":\"/home/u/src\",\"mcpServers\":[]}}\n"
        );
        assert_eq!(out.checkpoint, Some(Moment::BeforeRequest));
        assert_eq!(agent.s.cwd(), "/home/u/src");
    }

    #[test]
    fn an_answered_session_new_makes_the_agent_ready_with_the_name_initialize_gave() {
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&result(1, json!({"protocolVersion": 1, "agentInfo": {"name": "fake", "title": "Fake", "version": "1.0"}})));
        let out = agent.feed(&result(2, json!({"sessionId": "s1"})));
        assert_eq!(
            *agent.agent_state(),
            AgentState::Ready {
                // The readable title (`agents-session-title` decision 4).
                name: Some("Fake".into()),
                version: Some("1.0".into()),
                steering: false
            }
        );
        assert_eq!(out.checkpoint, Some(Moment::Started));
    }

    #[test]
    fn a_32022_with_its_supported_versions_fails_the_agent_naming_them() {
        let mut agent = Agent::new();
        agent.spawned();
        let out = agent.feed(&fixture_line("initialize-32022", 0));
        assert_eq!(
            *agent.agent_state(),
            AgentState::Failed {
                message: "the agent supports ACP version 2; Brindle speaks 1".into()
            }
        );
        assert!(out.release.is_some());
        assert!(out.stdin.is_empty(), "no session/new");
        assert_eq!(*agent.s.phase(), Phase::Refused);
    }

    #[test]
    fn several_supported_versions_are_all_named() {
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32022, "message": "no", "data": {"requested": 1, "supported": [2, 3]}}}).to_string());
        assert_eq!(
            *agent.agent_state(),
            AgentState::Failed {
                message: "the agent supports ACP versions 2, 3; Brindle speaks 1".into()
            }
        );
    }

    #[test]
    fn a_32022_without_well_formed_data_fails_naming_brindles_version() {
        let mut agent = Agent::new();
        agent.spawned();
        let out = agent.feed(&fixture_line("initialize-32022", 1));
        assert_eq!(
            *agent.agent_state(),
            AgentState::Failed {
                message: "the agent supports no ACP version Brindle speaks (1)".into()
            }
        );
        assert!(out.release.is_some());
    }

    #[test]
    fn a_success_with_another_protocol_version_fails_the_agent_naming_it() {
        let mut agent = Agent::new();
        agent.spawned();
        let out = agent.feed(&fixture_line("initialize-v2-reply", 0));
        assert_eq!(
            *agent.agent_state(),
            AgentState::Failed {
                message: "the agent speaks ACP version 2; Brindle speaks 1".into()
            }
        );
        assert!(out.release.is_some());
        assert!(!agent.sent_methods().contains(&"session/new"));
    }

    #[test]
    fn another_initialize_error_fails_the_agent_with_its_message() {
        let mut agent = Agent::new();
        agent.spawned();
        let out = agent.feed(&error(1, -32603, "internal error"));
        assert_eq!(
            *agent.agent_state(),
            AgentState::Failed {
                message: "the agent couldn't start: internal error".into()
            }
        );
        assert!(out.release.is_some());
    }

    /// `agents-bounds-no-silent-loss` task 2.1: a start's answers too long
    /// or unreadable refuse the start, saying so.
    #[test]
    fn an_initialize_or_new_session_answer_too_long_or_unreadable_refuses_the_start() {
        let mut agent = Agent::new();
        agent.spawned();
        agent.small_lines();
        let out = agent.feed(&long_answer(1));
        assert!(out.release.is_some());
        assert_eq!(
            *agent.agent_state(),
            AgentState::Failed {
                message: format!("the agent couldn't start: its answer to initialize {}", long_cause(1))
            }
        );
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&result(1, json!({"protocolVersion": 1})));
        let out = agent.feed(&bad_answer(2));
        assert!(out.release.is_some());
        assert_eq!(
            *agent.agent_state(),
            AgentState::Failed {
                message: "the agent couldn't start a session: its answer to session/new isn't one Brindle can read"
                    .into()
            }
        );
    }

    #[test]
    fn a_continue_answer_too_long_fails_naming_the_request() {
        let mut agent = Agent::ended();
        let id = agent.restart();
        agent.small_lines();
        agent.feed(&initialized(id, both()));
        let out = agent.feed(&long_answer(id + 1));
        assert!(out.release.is_some());
        assert_eq!(
            *agent.agent_state(),
            AgentState::Failed {
                message: format!(
                    "the agent couldn't continue the conversation: its answer to session/resume {}",
                    long_cause(id + 1)
                )
            }
        );
    }

    #[test]
    fn an_unreadable_initialize_answer_fails_the_agent() {
        let mut agent = Agent::new();
        agent.spawned();
        let out = agent.feed(&result(1, json!({"nothing": true})));
        assert!(matches!(agent.agent_state(), AgentState::Failed { .. }));
        assert!(out.release.is_some());
    }

    #[test]
    fn a_refused_agent_is_sent_nothing_more() {
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&fixture_line("initialize-v2-reply", 0));
        let out =
            agent.feed(r#"{"jsonrpc":"2.0","id":9,"method":"fs/read_text_file","params":{}}"#);
        assert!(out.stdin.is_empty());
        assert!(agent.feed("not json").events.is_empty());
    }

    #[test]
    fn a_refused_agents_exit_leaves_the_failed_state_and_adds_its_stderr_as_a_notice() {
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&fixture_line("initialize-32022", 0));
        let out = agent.step(Input::Exited {
            code: Some(1),
            stderr: b"only v2 here\n",
        });
        assert_eq!(shape(&out.events), ["added notice"]);
        assert_eq!(
            agent.notices(),
            ["the agent's standard error:\nonly v2 here\n"]
        );
        assert_eq!(
            *agent.agent_state(),
            AgentState::Failed {
                message: "the agent supports ACP version 2; Brindle speaks 1".into()
            }
        );
        let last_agent = agent.events.iter().rev().find_map(|event| match event {
            Event::Agent { state } => Some(state.clone()),
            Event::Added { .. }
            | Event::Appended { .. } | Event::Cited { .. }
            | Event::ToolChanged { .. }
            | Event::ToolItems { .. }
            | Event::ToolOutput { .. }
            | Event::Answered { .. }
            | Event::Replied { .. }
            | Event::Queue { .. }
            | Event::Turn { .. }
            | Event::AgentTurn { .. }
            | Event::Conversation { .. }
            | Event::Trimmed { .. }
            | Event::Cleared { .. }
            | Event::Pointed { .. }
            | Event::Rewound { .. }
            | Event::Commands { .. }
            | Event::Options { .. }
            | Event::Plan { .. }
            | Event::PlanAppended { .. }
            | Event::PlanRemoved { .. }
            | Event::Window { .. }
            | Event::Revised { .. }
            | Event::Compacted { .. }
            | Event::Suggested { .. }
            | Event::Child { .. }
            | Event::Asked(_)
            | Event::AskSettled { .. }
            | Event::Cut { .. }
            | Event::SentLooked { .. }
            | Event::Task { .. }
            | Event::TaskRemoved { .. }
            | Event::Goal { .. }
            | Event::RemoteControl { .. }
            | Event::Rules { .. } => None,
        });
        assert!(matches!(last_agent, Some(AgentState::Failed { .. })));
    }

    #[test]
    fn a_refused_agents_exit_with_empty_stderr_adds_nothing() {
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&fixture_line("initialize-32022", 0));
        let out = agent.step(Input::Exited {
            code: Some(1),
            stderr: b"",
        });
        assert!(out.events.is_empty());
    }

    #[test]
    fn auth_required_from_session_new_needs_a_login_and_keeps_the_agent_running() {
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&result(1, json!({"protocolVersion": 1})));
        let out = agent.feed(&error(2, -32000, "run agent login"));
        assert_eq!(
            *agent.agent_state(),
            AgentState::LoginRequired {
                message: "run agent login".into(),
                methods: Vec::new(),
            }
        );
        assert!(out.release.is_none());
        assert_eq!(agent.activity(), Activity::Error);
        assert_eq!(agent.prompt("hi").reply, Some(Err(Refused::LoginRequired)));
        assert!(!agent.sent_methods().contains(&"authenticate"));
    }

    #[test]
    fn another_session_new_error_fails_the_start() {
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&result(1, json!({"protocolVersion": 1})));
        let out = agent.feed(&error(2, -32603, "no such directory"));
        assert_eq!(
            *agent.agent_state(),
            AgentState::Failed {
                message: "the agent couldn't start a session: no such directory".into()
            }
        );
        assert!(out.release.is_some());
    }

    /// OpenSpec change `agents-shared-process`, decision 10: a start refused
    /// in a process other sessions share lets it go to start again on its
    /// own, once, with the notice; a refusal there fails it as today.
    #[test]
    fn a_joiner_refused_in_a_shared_process_is_retried_alone_once() {
        let mut agent = Agent::new();
        agent.s.others = true;
        agent.spawned();
        agent.feed(&result(1, json!({"protocolVersion": 1})));
        let out = agent.feed(&error(2, -32603, "one session per process"));
        assert_eq!(out.release, Some(Release::Restart(Restart::Alone)));
        assert_eq!(agent.s.restarting(), Some(Restart::Alone));
        assert_eq!(agent.notices().last().map(String::as_str), Some(RETRIED_ALONE));
        assert!(matches!(agent.agent_state(), AgentState::Starting { .. }), "{:?}", agent.agent_state());

        // Started on its own, in an exclusive process no other session
        // shares, it refuses again: the start fails.
        agent.s.others = false;
        let id = agent.restart();
        agent.feed(&result(id, json!({"protocolVersion": 1})));
        let new = agent.last("session/new")["id"].as_u64().expect("an id");
        let out = agent.feed(&error(new, -32603, "one session per process"));
        assert_eq!(out.release, Some(Release::End));
        assert_eq!(agent.s.restarting(), None);
        assert_eq!(
            *agent.agent_state(),
            AgentState::Failed { message: "the agent couldn't start a session: one session per process".into() }
        );
    }

    #[test]
    fn a_refused_start_with_no_other_session_or_a_login_demand_isnt_retried() {
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&result(1, json!({"protocolVersion": 1})));
        let out = agent.feed(&error(2, -32603, "no"));
        assert_eq!(out.release, Some(Release::End));

        let mut agent = Agent::new();
        agent.s.others = true;
        agent.spawned();
        agent.feed(&result(1, json!({"protocolVersion": 1})));
        let out = agent.feed(&error(2, -32000, "log in first"));
        assert!(out.release.is_none());
        assert!(agent.s.needs_login());
    }

    /// OpenSpec change `agents-fast-start`, decisions 1 and 2: a prompt
    /// while the agent starts is queued in the slot, a second is refused,
    /// and `become_ready` sends the first once, after `session/new`.
    #[test]
    fn a_prompt_before_ready_is_queued_and_sent_once_at_ready() {
        let mut agent = Agent::new();
        agent.spawned();
        let out = agent.prompt("hi");
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(shape(&out.events), ["queue waiting"]);
        assert_eq!(out.checkpoint, Some(Moment::QueueChanged));
        assert!(matches!(agent.slot(), Slot::Waiting { text, .. } if text == "hi"));
        assert_eq!(agent.prompt("again").reply, Some(Err(Refused::AlreadyQueued)));
        agent.feed(&initialized(1, both()));
        assert_eq!(agent.sent_methods(), ["initialize", "session/new"], "nothing sent before the conversation");
        let out = agent.feed(&result(2, json!({"sessionId": "s1"})));
        assert_eq!(*agent.slot(), Slot::Empty);
        assert!(matches!(agent.s.phase(), Phase::Ready { .. }));
        assert_eq!(out.checkpoint, Some(Moment::BeforeRequest));
        assert_eq!(agent.sent_methods(), ["initialize", "session/new", "session/prompt"]);
        assert_eq!(agent.last("session/prompt")["params"]["prompt"][0]["text"], "hi");
        assert_eq!(*agent.turn_state(), TurnState::Working);
    }

    /// Bounds still apply first: nothing of a refused prompt is kept.
    #[test]
    fn an_oversized_prompt_while_starting_keeps_nothing() {
        let mut agent = Agent::new();
        agent.spawned();
        let big = "x".repeat(MAX_PROMPT + 1);
        assert!(matches!(agent.prompt(&big).reply, Some(Err(Refused::TooLong { .. }))));
        assert_eq!(*agent.slot(), Slot::Empty);
    }

    /// A prompt a start's login demand holds is refused, as before.
    #[test]
    fn a_prompt_at_a_login_demand_is_still_refused() {
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&result(1, json!({"protocolVersion": 1, "authMethods": [{"id": "k", "name": "K"}]})));
        agent.feed(&error(2, AUTH_REQUIRED, "Authentication required"));
        assert_eq!(agent.prompt("hi").reply, Some(Err(Refused::LoginRequired)));
        assert_eq!(*agent.slot(), Slot::Empty);
    }

    /// A start that ends holds the waiting prompt (decision 2): an exit
    /// before `initialize` is answered, and a refused version.
    #[test]
    fn a_start_that_ends_holds_the_waiting_prompt() {
        let mut agent = Agent::new();
        agent.spawned();
        assert_eq!(agent.prompt("hi").reply, Some(Ok(())));
        agent.step(Input::Exited { code: Some(1), stderr: b"" });
        assert!(matches!(agent.slot(), Slot::Held { reason: HoldReason::AgentStopped, .. }), "{:?}", agent.slot());

        let mut agent = Agent::new();
        agent.spawned();
        assert_eq!(agent.prompt("hi").reply, Some(Ok(())));
        agent.feed(&result(1, json!({"protocolVersion": 99})));
        assert!(matches!(agent.slot(), Slot::Held { reason: HoldReason::AgentStopped, .. }), "{:?}", agent.slot());
    }

    // --- exits and faults -----------------------------------------------

    #[test]
    fn an_exit_reports_its_status_and_the_end_of_its_stderr() {
        let mut agent = Agent::ready();
        let out = agent.step(Input::Exited {
            code: Some(1),
            stderr: b"loading\nfatal: no model\n",
        });
        assert_eq!(
            *agent.agent_state(),
            AgentState::Exited {
                code: Some(1),
                stderr: "loading\nfatal: no model\n".into()
            }
        );
        assert_eq!(out.checkpoint, Some(Moment::Stopped));
        assert!(
            agent
                .step(Input::Exited {
                    code: None,
                    stderr: b""
                })
                .events
                .is_empty()
        );
    }

    #[test]
    fn an_exit_mid_turn_fails_the_turn_and_cancels_the_waiting_permissions() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let entry = agent.ask(json!(0), &ALLOW_REJECT);
        let out = agent.step(Input::Exited {
            code: None,
            stderr: b"\x1b[31mkilled\xff",
        });
        assert!(out.stdin.is_empty(), "nothing is written to a gone agent");
        assert_eq!(
            shape(&out.events),
            ["answered", "turn failed", "agent exited"]
        );
        assert!(matches!(
            agent.s.transcript.entry(entry),
            Some(Entry::Permission {
                outcome: Some(PermissionOutcome::Cancelled),
                ..
            })
        ));
        assert_eq!(
            *agent.agent_state(),
            AgentState::Exited {
                code: None,
                stderr: "\u{fffd}[31mkilled\u{fffd}".into()
            }
        );
    }

    #[test]
    fn a_handling_fault_fails_the_agent_and_leaves_it_running_with_its_lines_ignored() {
        let mut agent = Agent::ready();
        let out = agent.step(Input::Fault {
            reason: "panicked at reduce.rs".into(),
        });
        assert!(out.release.is_none());
        assert_eq!(
            *agent.agent_state(),
            AgentState::Failed {
                message: "ACP handling failed: panicked at reduce.rs".into()
            }
        );
        assert!(agent.feed(&said("x")).events.is_empty());
        assert!(
            agent
                .feed(r#"{"jsonrpc":"2.0","id":4,"method":"fs/x"}"#)
                .stdin
                .is_empty()
        );
        let before = agent.s.lines().covers();
        agent.feed("more");
        assert_eq!(
            agent.s.lines().covers(),
            before + 5,
            "the bytes are still counted"
        );
    }

    #[test]
    fn an_exit_after_a_handling_fault_still_reports_the_exit() {
        let mut agent = Agent::ready();
        agent.step(Input::Fault {
            reason: "boom".into(),
        });
        agent.step(Input::Exited {
            code: Some(0),
            stderr: b"",
        });
        assert!(matches!(agent.agent_state(), AgentState::Exited { .. }));
    }

    #[test]
    fn a_fold_error_from_the_reducers_own_events_fails_the_handling() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.feed(&tool_call("call_1", "Write", "pending"));
        // A run pointing at the tool entry: the next chunk appends to it.
        agent.s.process.run = Some(Run {
            kind: RunKind::Agent,
            entry: EntryId(2),
            message: None,
        });
        let out = agent.feed(&said("x"));
        assert_eq!(shape(&out.events), ["turn failed", "agent failed"]);
        assert!(
            matches!(agent.agent_state(), AgentState::Failed { message } if message.contains("has no text to append to"))
        );
    }


    #[test]
    fn the_start_choice_follows_decision_2s_table() {
        let muted = Choice::Load {
            replay: Replay::Muted { updates: 0 },
        };
        let shown = Choice::Load {
            replay: Replay::Shown,
        };
        for (log, offered, choice) in [
            (Log::Kept, Continuation::ResumeAndLoad, Choice::Resume),
            (Log::Kept, Continuation::Resume, Choice::Resume),
            (Log::Kept, Continuation::Load, muted),
            (Log::Kept, Continuation::Neither, Choice::Neither),
            (Log::Fresh, Continuation::ResumeAndLoad, shown),
            (Log::Fresh, Continuation::Load, shown),
            (Log::Fresh, Continuation::Resume, Choice::Resume),
            (Log::Fresh, Continuation::Neither, Choice::Neither),
        ] {
            assert_eq!(choose(log, offered), choice, "{log:?} {offered:?}");
        }
    }

    // 2.1: the conversation is named.

    #[test]
    fn a_new_session_names_its_conversation_before_the_ready_state() {
        let mut agent = Agent::in_dir("/home/u/src");
        agent.spawned();
        agent.feed(&initialized(1, both()));
        let out = agent.feed(&result(2, json!({"sessionId": "s1"})));
        assert_eq!(shape(&out.events), ["conversation", "agent ready"]);
        assert_eq!(
            out.events[0],
            Event::Conversation {
                conversation: conversation_s1(Continuation::ResumeAndLoad)
            }
        );
        assert_eq!(out.checkpoint, Some(Moment::Started));
        // What the agent offered is what the conversation says.
        for (capabilities, continuation) in [
            (load_only(), Continuation::Load),
            (resume_only(), Continuation::Resume),
            (json!({}), Continuation::Neither),
        ] {
            let agent = Agent::ready_offering(capabilities);
            assert_eq!(
                agent.s.transcript().conversation(),
                Some(&conversation_s1(continuation))
            );
        }
    }

    #[test]
    fn an_exit_leaves_the_conversation_in_the_log_and_its_replay() {
        let agent = Agent::ended();
        assert!(matches!(agent.agent_state(), AgentState::Exited { .. }));
        let conversation = conversation_s1(Continuation::ResumeAndLoad);
        assert_eq!(agent.s.transcript().conversation(), Some(&conversation));
        assert!(agent.s.transcript().replay().contains(&Event::Conversation { conversation }));
        assert!(agent.s.continuable());
    }

    #[test]
    fn only_an_ended_agent_with_a_conversation_it_offered_to_continue_is_continuable() {
        assert!(!Agent::new().s.continuable(), "no conversation yet");
        assert!(!Agent::ready_offering(both()).s.continuable(), "still running");
        let mut neither = Agent::ready_offering(json!({}));
        neither.exit();
        assert!(!neither.s.continuable(), "neither offered");
        let mut never = Agent::new();
        never.spawned();
        never.feed(&initialized(1, both()));
        never.exit();
        assert!(!never.s.continuable(), "no ACP session was given");
        let mut lost = Agent::ready_offering(load_only());
        lost.step(Input::Lost {
            message: "its holder ended",
        });
        assert!(lost.s.continuable());
    }

    // 2.2: the start choice after the new agent's `initialize`.

    #[test]
    fn a_kept_log_resumes_when_the_new_agent_offers_resume() {
        let mut agent = Agent::ended();
        let before = agent.sent.len();
        let id = agent.restart();
        let out = agent.feed(&initialized(id, both()));
        assert_eq!(
            agent.sent_since(before).last(),
            Some(&json!({"jsonrpc": "2.0", "id": id + 1, "method": "session/resume",
                "params": {"sessionId": "s1", "cwd": "/home/u/src", "mcpServers": []}}))
        );
        assert_eq!(out.checkpoint, Some(Moment::BeforeRequest));
        assert!(matches!(agent.s.phase(), Phase::Resuming { log: Log::Kept, .. }));
        let out = agent.feed(&result(id + 1, json!({})));
        assert_eq!(shape(&out.events), ["conversation", "agent ready"]);
        assert_eq!(out.checkpoint, Some(Moment::Started));
        assert_eq!(
            *agent.agent_state(),
            AgentState::Ready {
                name: Some("fake".into()),
                version: Some("2.0".into()),
                steering: false
            }
        );
        assert_eq!(*agent.s.phase(), Phase::Ready { session: "s1".into() });
        let methods: Vec<&str> = agent
            .sent_since(before)
            .iter()
            .filter_map(|line| line["method"].as_str())
            .collect();
        assert_eq!(methods, ["initialize", "session/resume"], "no session/new");
    }

    #[test]
    fn a_kept_log_loads_muted_when_the_new_agent_offers_only_load() {
        let mut agent = Agent::ended();
        let id = agent.restart();
        agent.feed(&initialized(id, load_only()));
        assert_eq!(
            *agent.last("session/load"),
            json!({"jsonrpc": "2.0", "id": id + 1, "method": "session/load",
                "params": {"sessionId": "s1", "cwd": "/home/u/src", "mcpServers": []}})
        );
        assert!(matches!(
            agent.s.phase(),
            Phase::Loading {
                replay: Replay::Muted { updates: 0 },
                ..
            }
        ));
        assert!(!agent.sent_methods().contains(&"session/resume"));
    }

    #[test]
    fn a_fresh_log_loads_and_shows_the_replay_after_its_notice() {
        let mut agent = Agent::in_dir("/ignored");
        agent.s = AgentSession::continuing(
            conversation_s1(Continuation::Load),
            "0.3.0".into(),
            PathStyle::Posix,
        );
        assert_eq!(agent.s.cwd(), "/home/u/src", "the conversation's directory");
        agent.spawned();
        let out = agent.feed(&initialized(1, both()));
        assert_eq!(shape(&out.events), ["added notice", "agent starting"]);
        assert_eq!(*agent.agent_state(), AgentState::starting_in(StartStage::Continuing));
        assert_eq!(agent.notices(), [REPLAY_SHOWN]);
        assert_eq!(agent.last("session/load")["params"]["sessionId"], "s1");
        assert!(!agent.sent_methods().contains(&"session/new"));
    }

    #[test]
    fn a_fresh_log_resumes_with_a_warning_when_the_agent_offers_only_resume() {
        let mut agent = Agent::new();
        agent.s = AgentSession::continuing(conversation_s1(Continuation::Resume), "0.3.0".into(), PathStyle::Posix);
        agent.spawned();
        agent.feed(&initialized(1, resume_only()));
        assert_eq!(agent.last("session/resume")["params"]["sessionId"], "s1");
        let out = agent.feed(&result(2, json!({})));
        assert_eq!(
            shape(&out.events),
            ["conversation", "added notice", "agent ready"]
        );
        assert!(matches!(
            agent.last_entry().1,
            Entry::Notice { level: NoticeLevel::Warning, text, .. } if text == NOT_REPLAYED
        ));
        assert_eq!(
            agent.s.transcript().conversation(),
            Some(&conversation_s1(Continuation::Resume))
        );
    }

    #[test]
    fn a_new_agent_offering_neither_is_refused_and_sent_nothing_more() {
        let mut agent = Agent::ended();
        let before = agent.sent.len();
        let id = agent.restart();
        let out = agent.feed(&initialized(id, json!({})));
        assert!(out.release.is_some());
        assert_eq!(
            *agent.agent_state(),
            AgentState::Failed {
                message: CANT_CONTINUE.into()
            }
        );
        assert_eq!(agent.sent_since(before).len(), 1, "only initialize");
        agent.exit();
        assert!(matches!(agent.agent_state(), AgentState::Failed { .. }));
        assert!(!agent.s.continuable(), "the session ends as after a mismatch");
        assert_eq!(
            agent.step(Input::Restart).reply,
            Some(Err(Refused::CannotContinue))
        );
    }

    // 2.3: the replay, muted or shown.

    #[test]
    fn a_muted_replay_of_6_updates_leaves_the_log_as_it_was_plus_one_notice() {
        let mut agent = Agent::ended();
        let id = agent.restart();
        let kept = agent.entries();
        let next = agent.s.transcript().next_id();
        agent.feed(&initialized(id, load_only()));
        for line in [
            chunk("user_message_chunk", "first"),
            said("Done."),
            chunk("agent_thought_chunk", "hmm"),
            tool_call("call_9", "Edit", "completed"),
            tool_update("call_9", "completed"),
            // A plan is state, applied and not counted (`agents-plans`
            // decision 11); removing one the log doesn't hold sends nothing.
            update(json!({"sessionUpdate": "plan", "entries": []})),
            // One Brindle can't read still counts.
            update(json!({"sessionUpdate": "agent_message_chunk"})),
        ] {
            assert!(agent.feed(&line).events.is_empty(), "{line}");
        }
        // Another conversation's update isn't counted.
        agent.feed(
            &json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s2",
                "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "x"}}}})
            .to_string(),
        );
        assert_eq!(agent.entries(), kept);
        let out = agent.feed(&result(id + 1, json!(null)));
        assert_eq!(
            shape(&out.events),
            ["conversation", "added notice", "agent ready"]
        );
        let mut expected = kept;
        expected.push(Entry::Notice {
            level: NoticeLevel::Info,
            weight: brindle_transcript::NoticeWeight::Normal,
            text: "conversation continued; the agent's replay of 6 updates wasn't shown".into(),
        });
        assert_eq!(agent.entries(), expected);
        assert_eq!(agent.last_entry().0, next);
        assert_eq!(*agent.turn_state(), ended(StopReason::EndTurn), "no turn");
        // A live chunk afterwards is a new entry, not the old run's.
        agent.feed(&said("Back."));
        assert!(matches!(agent.last_entry().1, Entry::Agent { text, .. } if text == "Back."));
    }

    #[test]
    fn a_muted_load_applies_no_tool_content() {
        let mut agent = Agent::ended();
        let id = agent.restart();
        let kept = agent.entries();
        agent.feed(&initialized(id, load_only()));
        for line in [
            update(
                json!({"sessionUpdate": "tool_call", "toolCallId": "call_9", "title": "Edit",
                "content": [{"type": "diff", "path": "/a", "oldText": "1\n", "newText": "2\n"}],
                "rawInput": "x", "locations": [{"path": "/a"}]}),
            ),
            meta(
                "call_9",
                json!({"terminal_output_delta": {"terminal_id": "t9", "data": "out\n"}}),
            ),
        ] {
            assert!(agent.feed(&line).events.is_empty(), "{line}");
        }
        assert_eq!(agent.entries(), kept);
        assert!(agent.s.process.book.outputs.is_empty());
    }

    // The title across restarts (agents-session-title decision 3).

    /// [`Agent::ended`], its conversation titled `Old` before the exit.
    fn ended_titled() -> Agent {
        let mut agent = Agent::ready_offering(both());
        let id = agent.turn("first");
        agent.feed(&titled(json!("Old")));
        agent.feed(&said("Done."));
        agent.end(id, "end_turn");
        agent.exit();
        assert_eq!(title_of(&agent), Some("Old"));
        agent
    }

    #[test]
    fn a_resume_of_the_same_session_keeps_its_title() {
        let mut agent = ended_titled();
        let id = agent.restart();
        agent.feed(&initialized(id, both()));
        let out = agent.feed(&result(id + 1, json!({})));
        assert_eq!(shape(&out.events), ["conversation", "agent ready"]);
        assert!(matches!(
            &out.events[0],
            Event::Conversation { conversation } if conversation.title.as_deref() == Some("Old")
        ));
        assert_eq!(title_of(&agent), Some("Old"));
    }

    #[test]
    fn a_muted_load_applies_a_replayed_title_without_counting_it() {
        let mut agent = ended_titled();
        let id = agent.restart();
        agent.feed(&initialized(id, load_only()));
        assert!(agent.feed(&said("Done.")).events.is_empty());
        let out = agent.feed(&titled(json!("New")));
        assert_eq!(shape(&out.events), ["conversation"]);
        let out = agent.feed(&result(id + 1, json!(null)));
        assert_eq!(
            shape(&out.events),
            ["conversation", "added notice", "agent ready"]
        );
        assert_eq!(
            agent.notices().last().map(String::as_str),
            Some("conversation continued; the agent's replay of 1 update wasn't shown")
        );
        assert_eq!(title_of(&agent), Some("New"));
    }

    #[test]
    fn a_login_restart_of_the_same_session_keeps_its_title() {
        let mut agent = Agent::ready_with_methods();
        let id = agent.turn("one");
        agent.feed(&titled(json!("Hello.txt file creation")));
        agent.feed(&error(id, AUTH_REQUIRED, "expired"));
        assert_eq!(agent.step(Input::Restart).reply, Some(Ok(())));
        let id = agent.restart();
        agent.feed(&initialized(id, resume_only()));
        let resume = agent.last("session/resume")["id"].as_u64().expect("an id");
        agent.feed(&result(resume, json!({})));
        assert!(matches!(agent.s.phase(), Phase::Ready { .. }));
        assert_eq!(title_of(&agent), Some("Hello.txt file creation"));
    }

    #[test]
    fn a_login_by_a_prompts_demand_keeps_the_title() {
        let mut agent = Agent::ready_with_methods();
        let id = agent.turn("one");
        agent.feed(&titled(json!("Named")));
        agent.feed(&error(id, AUTH_REQUIRED, "expired"));
        agent.login("oauth-personal");
        agent.feed(&result(agent.authenticate_id(), json!({})));
        assert!(matches!(agent.s.phase(), Phase::Ready { .. }));
        assert_eq!(title_of(&agent), Some("Named"));
    }

    #[test]
    fn a_new_server_session_starts_untitled_until_the_agent_names_it() {
        let mut agent = Agent::new();
        agent.s = AgentSession::continuing(conversation_s1(Continuation::Load), "0.3.0".into(), PathStyle::Posix);
        agent.spawned();
        agent.feed(&initialized(1, both()));
        // The shown replay's title names no conversation the log has yet.
        assert_eq!(agent.feed(&titled(json!("Before"))), Output::default());
        agent.feed(&result(2, json!(null)));
        assert!(matches!(agent.s.phase(), Phase::Ready { .. }));
        assert_eq!(title_of(&agent), None);
        agent.feed(&titled(json!("After")));
        assert_eq!(title_of(&agent), Some("After"));
    }

    #[test]
    fn a_muted_count_of_one_update_is_singular() {
        assert_eq!(
            muted_notice(1),
            "conversation continued; the agent's replay of 1 update wasn't shown"
        );
    }

    #[test]
    fn a_shown_replay_of_a_user_and_an_agent_message_gives_two_entries() {
        let mut agent = Agent::new();
        agent.s = AgentSession::continuing(conversation_s1(Continuation::Load), "0.3.0".into(), PathStyle::Posix);
        agent.spawned();
        agent.feed(&initialized(1, both()));
        agent.feed(&chunk("user_message_chunk", "hi"));
        agent.feed(&said("hel"));
        agent.feed(&said("lo"));
        let out = agent.feed(&result(2, json!({})));
        assert_eq!(shape(&out.events), ["conversation", "agent ready"]);
        assert_eq!(
            agent.entries(),
            [
                Entry::Notice {
                    level: NoticeLevel::Info,
                    weight: brindle_transcript::NoticeWeight::Normal,
                    text: REPLAY_SHOWN.into()
                },
                Entry::user("hi"),
                Entry::agent("hello"),
            ]
        );
        assert_eq!(*agent.turn_state(), TurnState::Idle);
        assert_eq!(agent.activity(), Activity::Idle);
        agent.feed(&said("again"));
        assert_eq!(agent.entries().len(), 4, "the replay's run ended");
    }

    #[test]
    fn a_permission_request_during_a_muted_load_is_logged_and_answerable() {
        let mut agent = Agent::ended();
        let id = agent.restart();
        agent.feed(&initialized(id, load_only()));
        let entry = agent.ask(json!(0), &ALLOW_REJECT);
        assert!(matches!(
            agent.last_entry().1,
            Entry::Permission { outcome: None, .. }
        ));
        agent.feed(&result(id + 1, json!({})));
        assert_eq!(
            agent
                .cmd(Command::Answer {
                    entry,
                    option: Some("allow-once".into())
                })
                .reply,
            Some(Ok(()))
        );
        assert_eq!(agent.sent.last().map(|line| &line["id"]), Some(&json!(0)));
    }

    // 2.4: the answers to session/resume and session/load.

    #[test]
    fn a_continue_answered_32000_needs_a_login_and_keeps_the_agent() {
        for (capabilities, method, continuation) in [
            (both(), "session/resume", Continuation::ResumeAndLoad),
            (load_only(), "session/load", Continuation::Load),
        ] {
            let mut agent = Agent::ended();
            let id = agent.restart();
            agent.feed(&initialized(id, capabilities));
            let out = agent.feed(&error(id + 1, AUTH_REQUIRED, "log in first"));
            assert!(out.release.is_none());
            assert_eq!(
                *agent.agent_state(),
                AgentState::LoginRequired {
                    message: "log in first".into(),
                    methods: Vec::new(),
                }
            );
            // After a login, the same continue of the same conversation
            // into the kept log.
            let Phase::LoginRequired(login) = agent.s.phase() else {
                panic!("{:?}", agent.s.phase());
            };
            assert_eq!(
                login.then,
                AfterLogin::Start(Start::Continue {
                    conversation: conversation_s1(continuation),
                    log: Log::Kept,
                    origin: ContinueOrigin::Named,
                })
            );
            assert_eq!(agent.last(method)["params"]["sessionId"], json!("s1"));
        }
    }

    #[test]
    fn after_a_login_a_continue_is_sent_again_and_continues() {
        let mut agent = Agent::ended();
        let id = agent.restart();
        agent.feed(&initialized_with_methods(id, both()));
        agent.feed(&error(id + 1, AUTH_REQUIRED, "log in first"));
        assert_eq!(agent.login("oauth-personal").reply, Some(Ok(())));
        let n = agent.sent.len();
        agent.feed(&result(id + 2, json!({})));
        let methods: Vec<&Value> = agent.sent_since(n).iter().map(|l| &l["method"]).collect();
        assert_eq!(methods, [&json!("session/resume")]);
        agent.feed(&result(id + 3, json!({})));
        assert_eq!(
            *agent.s.phase(),
            Phase::Ready {
                session: "s1".into()
            }
        );
        assert_eq!(agent.notices().last().map(String::as_str), Some(RESTARTED));
    }

    #[test]
    fn a_continue_answered_with_another_error_fails_and_hangs_up() {
        let mut agent = Agent::ended();
        let id = agent.restart();
        agent.feed(&initialized(id, both()));
        let out = agent.feed(&error(id + 1, -32603, "no such session"));
        assert!(out.release.is_some());
        let failed = AgentState::Failed {
            message: "the agent couldn't continue the conversation: no such session".into(),
        };
        assert_eq!(*agent.agent_state(), failed);
        assert_eq!(out.checkpoint, Some(Moment::Stopped));
        agent.step(Input::Exited {
            code: Some(0),
            stderr: b"bye\n",
        });
        assert_eq!(*agent.agent_state(), failed, "its exit leaves the failure");
        assert!(!agent.s.continuable());
    }

    #[test]
    fn an_unreadable_continue_answer_fails_naming_the_request() {
        for (capabilities, method) in [(both(), "session/resume"), (load_only(), "session/load")] {
            let mut agent = Agent::ended();
            let id = agent.restart();
            agent.feed(&initialized(id, capabilities));
            let out = agent.feed(&result(id + 1, json!("done")));
            assert!(out.release.is_some());
            assert_eq!(
                *agent.agent_state(),
                AgentState::Failed {
                    message: format!(
                        "the agent couldn't continue the conversation: its answer to {method} isn't one Brindle can read"
                    )
                }
            );
        }
    }

    #[test]
    fn output_lost_mid_continue_fails_it() {
        let mut agent = Agent::ended();
        let id = agent.restart();
        agent.feed(&initialized(id, both()));
        let out = agent.step(Input::OutputLost);
        assert!(out.release.is_some());
        assert_eq!(
            *agent.agent_state(),
            AgentState::Failed {
                message: "the agent couldn't continue the conversation: output was lost while the terminal server restarted".into()
            }
        );
    }

    // 2.5: restart and a lost holder.

    #[test]
    fn a_restart_adds_its_notice_starts_the_agent_and_asks_for_no_checkpoint() {
        let mut agent = Agent::ended();
        let out = agent.step(Input::Restart);
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(shape(&out.events), ["added notice", "agent starting"]);
        assert_eq!(agent.notices().last().map(String::as_str), Some(RESTARTED));
        assert_eq!(out.checkpoint, None);
        assert!(out.stdin.is_empty() && out.release.is_none());
        assert!(matches!(
            agent.s.phase(),
            Phase::Spawning {
                start: Start::Continue { log: Log::Kept, .. }
            }
        ));
        assert_eq!(agent.s.lines().covers(), 0, "the new holder session's");
        // The new process is greeted by its connection, not the session.
        let out = agent.spawned();
        assert_eq!(agent.sent.last().map(|line| line["method"].clone()), Some(json!("initialize")));
        assert!(!out.stdin.is_empty());
    }

    #[test]
    fn ids_continue_after_a_restart() {
        let mut agent = Agent::ended();
        let next_request = agent.s.rpc().next_id();
        let last_entry = agent.last_entry().0;
        let id = agent.restart();
        assert_eq!(id, next_request, "request ids go on");
        agent.feed(&initialized(id, both()));
        agent.feed(&result(id + 1, json!({})));
        agent.turn("again");
        let (user, entry) = agent
            .s
            .transcript()
            .entries()
            .find(|(_, entry)| matches!(entry, Entry::User { text, .. } if text == "again"))
            .map(|(id, entry)| (id, entry.clone()))
            .expect("the prompt's entry");
        assert!(matches!(entry, Entry::User { .. }));
        // The restart's notice took the next id, the prompt the one after.
        assert_eq!(user, EntryId(last_entry.0 + 2));
        assert_eq!(agent.prompt_id(), id + 2);
    }

    #[test]
    fn the_turn_in_flight_at_an_exit_fails_and_is_never_sent_to_the_new_agent() {
        let mut agent = Agent::ready_offering(both());
        agent.turn("fix it");
        agent.exit();
        assert_eq!(
            *agent.turn_state(),
            TurnState::failed("the agent exited")
        );
        let before = agent.sent.len();
        let id = agent.restart();
        agent.feed(&initialized(id, both()));
        let out = agent.feed(&result(id + 1, json!({})));
        assert!(out.stdin.is_empty(), "nothing sent on its own");
        let after = serde_json::to_string(agent.sent_since(before)).expect("JSON");
        assert!(!after.contains("fix it"), "{after}");
        assert!(matches!(agent.turn_state(), TurnState::Failed { .. }));
    }

    #[test]
    fn a_held_prompt_can_be_sent_again_once_the_continued_agent_is_ready_and_not_before() {
        let mut agent = Agent::ready_offering(both());
        agent.turn("first");
        agent.prompt("next");
        agent.exit();
        assert_eq!(*agent.slot(), held("next", HoldReason::AgentStopped));
        let before = agent.sent.len();
        let id = agent.restart();
        assert_eq!(
            agent.cmd(Command::Resend).reply,
            Some(Err(Refused::NotReady))
        );
        agent.feed(&initialized(id, both()));
        assert_eq!(
            agent.cmd(Command::Resend).reply,
            Some(Err(Refused::NotReady))
        );
        assert_eq!(*agent.slot(), held("next", HoldReason::AgentStopped));
        let out = agent.feed(&result(id + 1, json!({})));
        assert!(out.stdin.is_empty(), "not sent on its own");
        let methods: Vec<&str> = agent
            .sent_since(before)
            .iter()
            .filter_map(|line| line["method"].as_str())
            .collect();
        assert_eq!(methods, ["initialize", "session/resume"]);
        assert_eq!(agent.cmd(Command::Resend).reply, Some(Ok(())));
        assert_eq!(agent.last("session/prompt")["params"]["prompt"][0]["text"], "next");
        assert_eq!(*agent.slot(), Slot::Empty);
    }

    #[test]
    fn a_permission_cancelled_at_the_exit_stays_cancelled_and_is_never_answered_again() {
        let mut agent = Agent::ready_offering(both());
        agent.turn("first");
        let entry = agent.ask(json!(5), &ALLOW_REJECT);
        agent.exit();
        let cancelled = |agent: &Agent| {
            matches!(
                agent.s.transcript().entry(entry),
                Some(Entry::Permission {
                    outcome: Some(PermissionOutcome::Cancelled),
                    ..
                })
            )
        };
        assert!(cancelled(&agent));
        let before = agent.sent.len();
        let id = agent.restart();
        agent.feed(&initialized(id, both()));
        agent.feed(&result(id + 1, json!({})));
        assert!(cancelled(&agent));
        assert!(agent.s.rpc().waiting().is_empty());
        assert!(
            agent.sent_since(before).iter().all(|line| line.get("result").is_none()),
            "no answer to the old request"
        );
        assert_eq!(
            agent
                .cmd(Command::Answer {
                    entry,
                    option: Some("allow-once".into())
                })
                .reply,
            Some(Err(Refused::AlreadyAnswered { entry }))
        );
    }

    #[test]
    fn a_restart_is_refused_unless_the_agent_ended_with_a_conversation_to_continue() {
        let mut running = Agent::ready_offering(both());
        let out = running.step(Input::Restart);
        assert_eq!(out.reply, Some(Err(Refused::NotEnded)));
        assert!(out.events.is_empty() && out.stdin.is_empty());
        let mut starting = Agent::ended();
        starting.restart();
        assert_eq!(
            starting.step(Input::Restart).reply,
            Some(Err(Refused::NotEnded))
        );
        let mut neither = Agent::ready_offering(json!({}));
        neither.exit();
        assert_eq!(
            neither.step(Input::Restart).reply,
            Some(Err(Refused::CannotContinue))
        );
        let mut refused = Agent::new();
        refused.spawned();
        refused.feed(&result(1, json!({"protocolVersion": 2})));
        refused.exit();
        assert_eq!(
            refused.step(Input::Restart).reply,
            Some(Err(Refused::CannotContinue))
        );
        for (refusal, text) in [
            (Refused::NotEnded, "the agent hasn't ended"),
            (
                Refused::CannotContinue,
                "the agent can't continue this conversation",
            ),
            (Refused::Lost, "the agent was lost with its holder"),
        ] {
            assert_eq!(refusal.to_string(), text);
        }
    }

    #[test]
    fn a_restart_that_couldnt_be_placed_returns_to_ended_and_can_be_tried_again() {
        let mut agent = Agent::ended();
        assert_eq!(agent.step(Input::Restart).reply, Some(Ok(())));
        agent.step(Input::Exited {
            code: None,
            stderr: b"no such file: fake-agent",
        });
        assert_eq!(
            *agent.agent_state(),
            AgentState::Exited {
                code: None,
                stderr: "no such file: fake-agent".into()
            }
        );
        assert!(agent.s.continuable());
        agent.restart();
    }

    #[test]
    fn a_lost_holder_ends_the_agent_as_an_exit_does_but_lost() {
        let mut agent = Agent::ready_offering(load_only());
        agent.turn("first");
        let entry = agent.ask(json!(1), &ALLOW_REJECT);
        agent.prompt("next");
        let out = agent.step(Input::Lost {
            message: "its holder ended",
        });
        assert_eq!(
            shape(&out.events),
            ["answered", "queue held", "turn failed", "agent lost"]
        );
        assert!(matches!(
            agent.s.transcript().entry(entry),
            Some(Entry::Permission {
                outcome: Some(PermissionOutcome::Cancelled),
                ..
            })
        ));
        assert_eq!(*agent.slot(), held("next", HoldReason::AgentStopped));
        assert_eq!(
            *agent.turn_state(),
            TurnState::failed("the agent exited")
        );
        assert_eq!(
            *agent.agent_state(),
            AgentState::Lost {
                message: "its holder ended".into()
            }
        );
        assert_eq!(*agent.s.phase(), Phase::Lost);
        assert_eq!(out.checkpoint, Some(Moment::Stopped));
        assert_eq!(agent.activity(), Activity::Error);
        assert_eq!(agent.prompt("x").reply, Some(Err(Refused::Lost)));
        // Nothing more ends it.
        assert!(agent.exit().events.is_empty());
        assert!(agent
            .step(Input::Lost {
                message: "again"
            })
            .events
            .is_empty());
        let id = agent.restart();
        agent.feed(&initialized(id, load_only()));
        assert_eq!(agent.last("session/load")["params"]["sessionId"], "s1");
    }

    // --- a continue's origin (agents-reducer-phase-flags) ----------------

    /// Decision 2: a choice, the only maker of a chosen continue, always
    /// continues into the choosing session's fresh log.
    #[test]
    fn a_chosen_conversation_continues_with_a_chosen_origin_into_a_fresh_log() {
        // Offering both, a fresh log loads it, its replay shown.
        let mut loading = Agent::choosing_offering(listing_offered());
        loading.choose(Some("s7"));
        assert!(matches!(
            loading.s.phase(),
            Phase::Loading {
                replay: Replay::Shown,
                origin: ContinueOrigin::Chosen,
                ..
            }
        ));
        // Offering resume alone, it resumes into the fresh log.
        let mut resuming = Agent::choosing_offering(json!({"sessionCapabilities": {"resume": {}, "list": {}}}));
        resuming.choose(Some("s7"));
        assert!(matches!(
            resuming.s.phase(),
            Phase::Resuming {
                log: Log::Fresh,
                origin: ContinueOrigin::Chosen,
                ..
            }
        ));
        // A spawn naming a conversation is no choice.
        assert!(matches!(
            Agent::shown_load().s.phase(),
            Phase::Loading {
                origin: ContinueOrigin::Named,
                ..
            }
        ));
    }

    /// A login interrupts a choice and doesn't replace it: the agent
    /// started again for the login still returns to choosing when it
    /// can't continue the conversation chosen (decision 2).
    #[test]
    fn a_chosen_continue_refused_after_a_restart_for_a_login_returns_to_choosing() {
        let mut agent = Agent::choosing_offering(json!({"sessionCapabilities": {"resume": {}, "list": {}}}));
        agent.choose(Some("s7"));
        let id = agent.last("session/resume")["id"].as_u64().expect("an id");
        agent.feed(&error(id, AUTH_REQUIRED, "log in first"));
        assert!(matches!(agent.s.phase(), Phase::LoginRequired(_)));
        assert_eq!(agent.step(Input::Restart).reply, Some(Ok(())));
        assert!(matches!(
            agent.s.phase(),
            Phase::Restarting {
                start: Start::Continue {
                    origin: ContinueOrigin::Chosen,
                    ..
                },
                restart: Restart::Login,
            }
        ));
        // Its exit: the core steps the restart again.
        agent.step(Input::Restart);
        agent.spawned();
        let id = agent.last("initialize")["id"].as_u64().expect("an id");
        // The new agent offers neither resume nor load.
        let out = agent.feed(&initialized(id, json!({"sessionCapabilities": {"list": {}}})));
        assert!(out.release.is_none(), "the agent stays to choose again");
        assert!(matches!(agent.s.phase(), Phase::Choosing { .. }));
        assert_eq!(
            *agent.agent_state(),
            AgentState::Choosing {
                message: Some(CANT_CONTINUE.into())
            }
        );
    }

    /// The same path from a kept log's restart: a named continue's refusal
    /// fails the agent (decision 2).
    #[test]
    fn a_named_continue_refused_after_a_restart_for_a_login_fails_the_agent() {
        let mut agent = Agent::ended();
        let id = agent.restart();
        agent.feed(&initialized(id, resume_only()));
        let resume = agent.last("session/resume")["id"].as_u64().expect("an id");
        agent.feed(&error(resume, AUTH_REQUIRED, "log in first"));
        assert!(matches!(agent.s.phase(), Phase::LoginRequired(_)));
        assert_eq!(agent.step(Input::Restart).reply, Some(Ok(())));
        assert!(matches!(
            agent.s.phase(),
            Phase::Restarting {
                start: Start::Continue {
                    log: Log::Kept,
                    origin: ContinueOrigin::Named,
                    ..
                },
                restart: Restart::Login,
            }
        ));
        agent.step(Input::Restart);
        agent.spawned();
        let id = agent.last("initialize")["id"].as_u64().expect("an id");
        let out = agent.feed(&initialized(id, json!({})));
        assert!(out.release.is_some(), "the agent is hung up");
        assert_eq!(*agent.s.phase(), Phase::Refused);
        assert_eq!(
            *agent.agent_state(),
            AgentState::Failed {
                message: CANT_CONTINUE.into()
            }
        );
    }

    // --- closing what a process left open (agents-process-lifecycle) -----

    /// A-3: the restart after a terminal login hangs the old agent up, so
    /// the permission it asked is closed before the new one is shown
    /// starting, and no answer to it ever reaches either agent.
    #[test]
    fn a_permission_waiting_at_a_login_restart_is_recorded_cancelled_before_the_agent_starts() {
        let mut agent = Agent::ready_with_methods();
        let id = agent.turn("one");
        agent.feed(&said("Working"));
        let entry = agent.ask(json!("p7"), &ALLOW_REJECT);
        agent.feed(&error(id, AUTH_REQUIRED, "expired"));
        let out = agent.step(Input::Restart);
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(shape(&out.events), ["answered", "added notice", "agent starting"]);
        assert_eq!(
            out.events.first(),
            Some(&Event::Answered {
                id: entry,
                outcome: PermissionOutcome::Cancelled
            })
        );
        assert!(out.stdin.is_empty(), "nothing goes to an agent being hung up");
        assert!(out.release.is_some());

        // The new agent takes up the session, is sent nothing for the
        // request, and a late answer to it is refused naming it.
        let sent = agent.sent.len();
        let id = agent.restart();
        agent.feed(&initialized(id, resume_only()));
        let resume = agent.last("session/resume")["id"].as_u64().expect("an id");
        agent.feed(&result(resume, json!({})));
        assert_eq!(*agent.s.phase(), Phase::Ready { session: "s1".into() });
        assert_eq!(
            agent
                .cmd(Command::Answer {
                    entry,
                    option: Some("allow-once".into())
                })
                .reply,
            Some(Err(Refused::AlreadyAnswered { entry }))
        );
        assert!(
            agent.sent_since(sent).iter().all(|line| line["id"] != json!("p7")),
            "{:?}",
            agent.sent_since(sent)
        );
    }

    /// A-3: a list out to the agent being hung up for its login restart is
    /// refused there, and the next goes to the new agent.
    #[test]
    fn a_list_out_at_a_login_restart_is_refused_saying_the_agent_is_started_again() {
        let mut agent = Agent::ready_with_methods();
        agent.s.lists = true;
        let id = agent.turn("one");
        assert_eq!(agent.list(3, None).reply, Some(Ok(())));
        agent.feed(&error(id, AUTH_REQUIRED, "expired"));
        let out = agent.step(Input::Restart);
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(
            out.listed,
            Some(ListAnswer {
                req: 3,
                result: Err("the agent is started again after its login".into())
            })
        );
        assert!(agent.s.rpc.listing().is_none());
        let id = agent.restart();
        agent.feed(&initialized(id, json!({"sessionCapabilities": {"resume": {}, "list": {}}})));
        let resume = agent.last("session/resume")["id"].as_u64().expect("an id");
        agent.feed(&result(resume, json!({})));
        assert_eq!(agent.list(4, None).reply, Some(Ok(())));
    }

    /// Observation 6: a step that faults sends nothing it asked for; the
    /// prompt here is never written, though its id was taken.
    #[test]
    fn a_fold_error_writes_nothing_the_faulted_step_asked_for() {
        let mut agent = Agent::ready();
        agent.event_limit = 1024;
        let out = agent.prompt(&"x".repeat(4096));
        assert!(
            matches!(agent.agent_state(), AgentState::Failed { .. }),
            "{:?}",
            agent.agent_state()
        );
        assert!(out.stdin.is_empty(), "{} bytes written", out.stdin.len());
        assert!(!agent.sent_methods().contains(&"session/prompt"));
    }

    /// A-3: after a handling fault the agent runs on, and no choice can
    /// come for what it asked; it is answered `cancelled`, as the log says.
    #[test]
    fn a_handling_fault_cancels_and_answers_the_waiting_permissions() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let entry = agent.ask(json!("p1"), &ALLOW_REJECT);
        let sent = agent.sent.len();
        let out = agent.step(Input::Fault {
            reason: "panicked at reduce.rs".into(),
        });
        assert!(out.release.is_none());
        assert_eq!(shape(&out.events), ["answered", "turn failed", "agent failed"]);
        assert_eq!(
            agent.s.transcript.entry(entry).and_then(|entry| match entry {
                Entry::Permission { outcome, .. } => outcome.clone(),
                _ => None,
            }),
            Some(PermissionOutcome::Cancelled)
        );
        let answers = agent.sent_since(sent);
        assert_eq!(answers.len(), 1, "{answers:?}");
        assert_eq!(answers[0]["id"], json!("p1"));
        assert_eq!(answers[0]["result"]["outcome"]["outcome"], json!("cancelled"));
    }

    /// A-3: a load the new agent refuses closes a permission it asked
    /// during the muted replay, and the turn it blocked is no longer
    /// blocked.
    #[test]
    fn a_refused_load_cancels_a_permission_asked_during_it_and_unblocks_the_turn() {
        let mut agent = Agent::ended();
        let id = agent.restart();
        agent.feed(&initialized(id, load_only()));
        let entry = agent.ask(json!("p9"), &ALLOW_REJECT);
        assert_eq!(*agent.turn_state(), TurnState::Blocked);
        let sent = agent.sent.len();
        let out = agent.feed(&error(id + 1, -32603, "no such session"));
        assert!(out.release.is_some());
        assert_eq!(shape(&out.events)[..2], ["answered", "turn idle"]);
        assert!(matches!(
            agent.s.transcript.entry(entry),
            Some(Entry::Permission {
                outcome: Some(PermissionOutcome::Cancelled),
                ..
            })
        ));
        assert!(agent.sent_since(sent).is_empty(), "nothing goes to a refused agent");
        assert!(matches!(agent.agent_state(), AgentState::Failed { .. }));
    }

    // --- the replay's end (`agents-air-extensions` decision 10) ----------

    fn replay_end() -> String {
        update(json!({"sessionUpdate": "session_info_update",
            "_meta": {"jetbrains": {"air": {"version": 1, "loadReplayEnd": true}}}}))
    }

    #[test]
    fn past_a_muted_replays_end_updates_are_live_and_uncounted() {
        let mut agent = Agent::muted_load();
        let kept = agent.entries().len();
        assert!(agent.feed(&said("Replayed.")).events.is_empty());
        assert!(agent.feed(&replay_end()).events.is_empty());
        assert!(matches!(agent.s.phase(), Phase::Loading { end: ReplayEnd::Seen, replay: Replay::Muted { updates: 1 }, .. }));
        // Live: applied, not counted.
        assert_eq!(shape(&agent.feed(&said("Live.")).events), ["added agent"]);
        assert_eq!(agent.entries().len(), kept + 1);
        assert!(matches!(agent.s.phase(), Phase::Loading { replay: Replay::Muted { updates: 1 }, .. }));
        let id = agent.load_id();
        agent.feed(&result(id, json!(null)));
        assert!(matches!(agent.s.phase(), Phase::Ready { .. }));
        assert!(agent.notices().contains(&"conversation continued; the agent's replay of 1 update wasn't shown".to_owned()));
    }

    #[test]
    fn past_a_shown_replays_end_updates_are_applied_as_before() {
        let mut agent = Agent::shown_load();
        assert_eq!(shape(&agent.feed(&said("Replayed.")).events), ["added agent"]);
        agent.feed(&replay_end());
        assert!(matches!(agent.s.phase(), Phase::Loading { end: ReplayEnd::Seen, replay: Replay::Shown, .. }));
        assert_eq!(shape(&agent.feed(&said(" Live.")).events), ["appended"]);
        let id = agent.load_id();
        agent.feed(&result(id, json!(null)));
        assert!(matches!(agent.s.phase(), Phase::Ready { .. }));
    }

    /// The load's answer stays authoritative: refused after the replay's
    /// end, the load fails as before.
    #[test]
    fn a_load_refused_after_its_replays_end_fails() {
        let mut agent = Agent::muted_load();
        agent.feed(&replay_end());
        let id = agent.load_id();
        let out = agent.feed(&error(id, -32603, "no such session"));
        assert!(out.release.is_some());
        assert!(matches!(agent.agent_state(), AgentState::Failed { .. }));
    }

    #[test]
    fn the_replays_end_is_ignored_outside_a_load() {
        let mut agent = Agent::ready();
        let before = agent.s.phase().clone();
        assert!(agent.feed(&replay_end()).events.is_empty());
        assert_eq!(*agent.s.phase(), before);
        // Nor is it kept in the conversation's details.
        let details = &agent.s.transcript().conversation().unwrap().details.info;
        assert!(details.get("_meta").is_none(), "{details:?}");
    }

    /// A-3: the exit closed what the agent had out; the restart after it
    /// has nothing left to close.
    #[test]
    fn a_restart_after_an_exit_answers_nothing_already_closed() {
        let mut agent = Agent::ready_offering(both());
        agent.turn("one");
        agent.ask(json!("p2"), &ALLOW_REJECT);
        let out = agent.exit();
        assert_eq!(shape(&out.events), ["answered", "turn failed", "agent exited"]);
        let out = agent.step(Input::Restart);
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(shape(&out.events), ["added notice", "agent starting"]);
        let sent = agent.sent.len();
        agent.spawned();
        assert_eq!(
            agent
                .sent_since(sent)
                .iter()
                .filter_map(|line| line["method"].as_str())
                .collect::<Vec<_>>(),
            ["initialize"]
        );
    }

    /// C-4: a session has ended once its exit or loss is stepped, and not
    /// before, nor once its agent is started again.
    #[test]
    fn a_session_has_ended_once_its_exit_or_loss_is_stepped() {
        let mut agent = Agent::ready_offering(both());
        assert!(!agent.s.has_ended());
        agent.exit();
        assert!(agent.s.has_ended());
        agent.step(Input::Restart);
        assert!(!agent.s.has_ended(), "started again");

        let mut lost = Agent::ready();
        lost.step(Input::Lost { message: "its holder ended" });
        assert!(lost.s.has_ended());
        // A failed handling isn't an end: the agent runs on.
        let mut failed = Agent::ready();
        failed.step(Input::Fault {
            reason: "boom".into(),
        });
        assert!(!failed.s.has_ended());
    }

    /// A respawn keeps nothing of the old process: its line in progress,
    /// its chunk run, its bad-line run, and its tool calls and outputs.
    #[test]
    fn a_respawn_leaves_no_state_of_the_old_process() {
        let mut agent = Agent::ready();
        agent.step(Input::Stdout(b"{\"jsonrpc\": \"2.0\", \"method\": \"half"));
        agent.s.process.run = Some(Run {
            kind: RunKind::Agent,
            entry: EntryId(1),
            message: None,
        });
        agent.s.process.bad = Some(BadRun {
            lines: 3,
            last: agent.now,
        });
        agent.s.process.book.tools.insert("c1".into(), EntryId(1));
        let open = OpenOutput {
            entry: EntryId(1),
            item: 0,
            filter: crate::acp::plain::State::default(),
        };
        agent.s.process.book.outputs.insert("t1".into(), open);
        assert_ne!(agent.s.process.lines, Lines::new(), "a line in progress");
        let mut step = Step {
            s: &mut agent.s,
            out: Output::default(),
            fault: None,
            now: agent.now,
            event_limit: MAX_EVENT,
            repeats: false,
            doubled: false,
            asking: Vec::new(),
        };
        let next = step.s.transcript.next_id();
        step.respawn(Start::New);
        assert_eq!(agent.s.process, Process::starting_at(next));
        assert_eq!(agent.s.process.book.tool_epoch, next);
    }
}
