//! The requests the zone sent and their answers: what a reply or a
//! request that wasn't sent does, and whether a prompt lost with the link
//! was taken.

use std::collections::BTreeMap;

use crate::FirstPrompt;
use crate::agent::transcript::{AgentState, Entry, EntryId, Slot, Window};

use super::{ChatModel, LINK_DOWN, NotSent, ReplyError, RequestId};
use super::attach::{Attached, SendStep, same_attachments};
use super::choosing::{LaunchChoice, ListDone, ListFor};
use super::options::ClearProgress;
use super::phase::AgentPhase;
use super::prompt::{Early, First, Origin, UNSENT, holds_again};
use super::queue::without_session;

/// Why a list couldn't go while the zone's session is still being set up.
pub const STARTING: &str = "the agent session is still starting";

/// What a refused or unsent dismissal's notice starts with (OpenSpec
/// change `agents-plans`).
pub const PLAN_NOT_DISMISSED: &str = "the plan wasn't dismissed";

/// A prompt whose answer was lost with the link, missing from the
/// reconnect's replay.
pub const PROMPT_NOT_TAKEN: &str = "the connection to the terminal server dropped before the prompt arrived; nothing was sent";

/// A prompt whose answer was lost with the link, when the replay can't tell
/// whether it arrived.
pub const PROMPT_MAYBE_TAKEN: &str =
    "the connection to the terminal server dropped as the prompt was sent; it may have reached the agent";

/// A prompt as the zone sent it: its text, and the newest entry the zone
/// held then, which the replay is searched after when its answer is lost
/// (decision 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptSent {
    pub text: String,
    /// Its attachments (OpenSpec change `agents-prompt-context`, decision
    /// 13): [`taken`] compares them as well as the text, and an answer that
    /// it was taken lets these go by their keys, no others.
    pub attachments: Vec<Attached>,
    pub after: Option<EntryId>,
}

/// A prompt whose answer was lost with the link, waiting for the
/// reconnect's replay to say whether the core took it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Uncertain {
    sent: PromptSent,
    /// The launch's first prompt, which was never in the input.
    first: bool,
}

/// The requests on their way, by id, and a prompt whose answer was lost
/// with the link (OpenSpec change `agents-model-state-ownership`, decision
/// 2): each request is answered once, a reset drops the fetches, and the
/// lost prompt is settled once.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Ledger {
    /// The only record of a fetch in flight ([`ChatModel::earlier`]).
    pending: BTreeMap<RequestId, Sent>,
    /// A prompt whose answer was lost with the link, until the reconnect's
    /// replay settles it.
    uncertain: Option<Uncertain>,
}

impl Ledger {
    /// A request went out as `request`.
    pub(super) fn sent(&mut self, request: RequestId, sent: Sent) {
        self.pending.insert(request, sent);
    }

    /// The answer to `request`: what it was, once.
    pub(super) fn take(&mut self, request: RequestId) -> Option<Sent> {
        self.pending.remove(&request)
    }

    /// What `request` was, while it waits.
    pub(super) fn get(&self, request: RequestId) -> Option<&Sent> {
        self.pending.get(&request)
    }

    /// Takes out the requests that `gone` says of: their ids, in order.
    pub(super) fn take_where(&mut self, mut gone: impl FnMut(&Sent) -> bool) -> Vec<RequestId> {
        let mut taken: Vec<RequestId> = self.pending.iter().filter(|(_, sent)| gone(sent)).map(|(&request, _)| request).collect();
        taken.sort_unstable();
        self.pending.retain(|request, _| !taken.contains(request));
        taken
    }

    /// Whether a request `kind` says is on its way.
    pub(super) fn holds(&self, kind: impl Fn(&Sent) -> bool) -> bool {
        self.pending.values().any(kind)
    }

    /// A reset: a fetch in flight belongs to the copy that is gone.
    pub(super) fn forget_fetches(&mut self) {
        self.pending.retain(|_, sent| *sent != Sent::Fetch);
    }

    /// Prompt `sent`'s answer was lost with the link (`first`: the
    /// launch's).
    pub(super) fn set_uncertain(&mut self, sent: PromptSent, first: bool) {
        self.uncertain = Some(Uncertain { sent, first });
    }

    /// The prompt whose answer was lost, to settle: once.
    pub(super) fn take_uncertain(&mut self) -> Option<Uncertain> {
        self.uncertain.take()
    }

    /// Whether a prompt's answer was lost and isn't settled yet.
    pub(super) fn uncertain(&self) -> bool {
        self.uncertain.is_some()
    }

    /// Whether a typed prompt, whose text the input holds, waits for its
    /// answer, or for the replay to settle it.
    pub(super) fn typed_in_flight(&self) -> bool {
        self.uncertain.as_ref().is_some_and(|uncertain| !uncertain.first) || self.holds(|sent| matches!(sent, Sent::Prompt(_)))
    }

    /// A new session: nothing sent before is answered on it.
    pub(super) fn forget(&mut self) {
        self.pending.clear();
        self.uncertain = None;
    }
}

/// Whether the core took a prompt whose answer was lost ([`taken`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    Yes,
    No,
    /// The replay's page doesn't reach back far enough to say.
    CantTell,
}

/// Whether the core took `prompt`, from the reconnect's replay: the slot
/// holds its cleaned text and attachments (queued behind a turn), or a user
/// entry after the one the zone held when it was sent does; it can't tell
/// when the replay's window starts past that entry's successor; else it
/// didn't.
pub fn taken(prompt: &PromptSent, entries: &[(EntryId, Entry)], window: Option<Window>, slot: &Slot) -> Taken {
    let kept = crate::agent::transcript::clean(&prompt.text);
    let queued = match slot {
        Slot::Waiting { text, attachments }
        | Slot::Held { text, attachments, .. }
        | Slot::Sending { text, attachments, .. } => {
            *text == kept && same_attachments(&prompt.attachments, attachments)
        }
        Slot::Empty => false,
    };
    let logged = entries.iter().any(|(id, entry)| {
        prompt.after.is_none_or(|after| *id > after)
            && matches!(entry, Entry::User { text, attachments, .. } if *text == kept && same_attachments(&prompt.attachments, attachments))
    });
    if queued || logged {
        return Taken::Yes;
    }
    let cut = window.is_some_and(|window| match prompt.after {
        Some(after) => window.from.0 > after.0.saturating_add(1),
        None => window.earlier > 0,
    });
    if cut { Taken::CantTell } else { Taken::No }
}

/// A request the zone sent, kept until its reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sent {
    /// A typed prompt ([`ChatModel::sent_prompt`]).
    Prompt(PromptSent),
    /// The launch's first prompt, put back as the draft if refused.
    FirstPrompt(PromptSent),
    Resend,
    Unqueue,
    Answer(EntryId),
    /// `AGENT_REPLY` to the question in the entry (OpenSpec change
    /// `agents-form-elicitation`): its outcome comes as an event; a
    /// refusal is the zone's reason, as an answer's is.
    Reply(EntryId),
    /// `AGENT_RESTART`, sent while the agent was `was`: a refusal shows it
    /// again.
    Restart { was: AgentState },
    /// `AGENT_LOGIN`: a refusal is shown beside the login row.
    Login,
    /// `AGENT_FETCH` (OpenSpec change `agents-log-paging`): its page comes
    /// as a change before the reply; a refusal shows on the Earlier row.
    Fetch,
    /// `AGENT_LIST` (OpenSpec change `agents-session-list`), for what it
    /// says: its page comes in place of the reply.
    List(ListFor),
    /// `AGENT_CHOOSE`: a refusal is shown beside the prompt input.
    Choose,
    /// `AGENT_SET_OPTION` (OpenSpec change `agents-commands`) for the
    /// option named `name`: a refusal goes to the window's notice line.
    SetOption { name: String },
    /// An upload of a send (OpenSpec change `agents-prompt-images`,
    /// decision 6): its begin, pieces and end answered as one; `OK` goes on
    /// to the send's next step, a refusal ends the send beside the prompt
    /// input, the draft kept.
    Upload,
    /// `AGENT_READ_ATTACHMENT` for user entry `entry`'s attachment `index`:
    /// a piece of its bytes comes in place of the reply; a refusal says the
    /// row's attachment is no longer kept.
    Read { entry: EntryId, index: usize },
    /// `AGENT_SET_TITLE` (OpenSpec change `agents-session-info`): a
    /// refusal goes to the window's notice line; one that couldn't go
    /// shows nothing, since the tab already reads the new name.
    SetTitle,
    /// `AGENT_DISMISS_PLAN` (OpenSpec change `agents-plans`): the plan
    /// goes when the server says it is removed; a refusal, or a request
    /// that couldn't go, goes to the window's notice line.
    DismissPlan,
    /// The predicted prompt's button pressed (OpenSpec change
    /// `agents-air-extensions`, decision 8): sent with no attachments, the
    /// draft left as it is whatever the answer; a refusal is shown beside
    /// the input, as a prompt's is.
    Suggested(PromptSent),
    /// `AGENT_RETRY` from a failure's Retry (decision 7): a refusal is
    /// shown beside the input, as a prompt's is.
    Retry,
    /// `AGENT_CLEAR` (OpenSpec change `agents-clear-rename`): a clear is
    /// under way from its sending; a refusal, or one that couldn't go,
    /// goes to the window's notice line.
    Clear,
    /// `AGENT_REWIND` to user entry `entry`, whose text it keeps
    /// (OpenSpec change `agents-air-session-management`, decision 4): the
    /// cut comes as the transcript's `Rewound` before the `OK`, which puts
    /// the text back into an empty input; a refusal, or one that couldn't
    /// go, goes to the window's notice line.
    Rewind { entry: EntryId, text: String },
    /// `AGENT_FORK` (decision 5): `AGENT_FORKED` answers it in place of
    /// the reply ([`ChatModel::forked`]); a refusal, or one that couldn't
    /// go, goes to the window's notice line.
    Fork,
    /// `AGENT_SEND_NOW` from the queue row's `Send now` (OpenSpec change
    /// `agents-prompt-ghost-text-send-now`): the slot's own events say what
    /// became of the message, an `OK` only that the core took the request;
    /// a refusal, or one that couldn't go, goes to the window's notice
    /// line. Held until answered, so a second press does nothing.
    SendNow,
    /// `AGENT_REMOTE` (OpenSpec change `agents-remote-control`): the state's
    /// own events say what became of it, an `OK` only that the agent was
    /// asked; a refusal, or one that couldn't go, goes to the window's
    /// notice line.
    RemoteControl,
    /// `AGENT_RULES` (OpenSpec change `agents-permission-rules`), which Brindle
    /// sends by itself: a refusal goes to the window's notice line, and one
    /// that couldn't go, or whose answer was lost, says nothing, since the next
    /// link is given them again.
    Rules,
    /// `AGENT_RULES_PAUSE`, as [`Sent::RemoteControl`]: the state's own event
    /// says that they are paused.
    RulesPause,
    /// `AGENT_ARCHIVE` or `AGENT_RENAME` of a listed conversation, from
    /// the conversations palette's row menu (decisions 6, 7 and 11): the
    /// answer goes to the palette, whatever it is.
    Tidy(Tidy),
    /// `AGENT_WATCH` of a subagent, or its end with `None` (OpenSpec change
    /// `agents-air-background-work`, decision 14): the page comes as the
    /// watched copy's change before the `OK`; a refusal, or one that
    /// couldn't go, takes the zone back to the main conversation with why
    /// on the notice line.
    Watch(Option<crate::agent::transcript::ThreadId>),
    /// `AGENT_FETCH` of the shown subagent's older entries: its page comes
    /// as the watched copy's change before the reply; a refusal shows on
    /// that subagent's Earlier row.
    ThreadFetch(crate::agent::transcript::ThreadId),
    /// `AGENT_PERMISSION` answering a request in a subagent's
    /// conversation: a refusal goes to the window's notice line, since that
    /// conversation has no prompt input to show it beside.
    AnswerIn,
    /// `AGENT_STOP_TASK` of the task named `name` (decision 10): its new
    /// state comes as the task's event; a refusal, or one that couldn't go,
    /// goes to the window's notice line.
    StopTask { name: String },
    /// `AGENT_GOAL` (decision 12): the goal's new snapshot comes as its
    /// event; a refusal, or one that couldn't go, goes to the window's
    /// notice line.
    Goal(crate::agent::transcript::GoalAction),
}

impl Sent {
    /// Whether it is a prompt, which another waits behind until it is
    /// answered.
    fn is_prompt(&self) -> bool {
        matches!(self, Self::Prompt(_) | Self::FirstPrompt(_) | Self::Suggested(_) | Self::Retry)
    }
}

/// What a palette's `AGENT_ARCHIVE` or `AGENT_RENAME` asked of a listed
/// conversation (OpenSpec change `agents-air-session-management`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tidy {
    /// Archive conversation `id`, or unarchive it.
    Archive { id: String, archived: bool },
    /// Give conversation `id` a title.
    Rename { id: String },
}

/// What a reply does to the prompt input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Replied {
    /// A prompt was accepted: its text leaves the input, which keeps what
    /// was typed since.
    Taken,
    /// The first prompt was refused, or a rewind removed a message the
    /// empty input takes back: it goes back into the input, before what was
    /// typed meanwhile.
    SetDraft(String),
    /// The first prompt was taken by the server, which holds it as waiting
    /// while the agent needs a login the zone can't run, the demand having
    /// come before this answer: the shell takes it out of the queue
    /// (`AGENT_UNQUEUE`) and makes it the draft, as [`First::Unqueue`] does.
    Unqueue(String),
    /// A list was answered (OpenSpec change `agents-session-list`).
    Listed(ListDone),
    /// A set was refused (OpenSpec change `agents-commands`, flag 11):
    /// this text goes to the window's notice line, and nothing changes.
    OptionRefused(String),
    /// An upload of a send was kept (OpenSpec change
    /// `agents-prompt-images`): the shell sends this next.
    Send(SendStep),
    /// A rename was refused (OpenSpec change `agents-session-info`): this
    /// text goes to the window's notice line, and nothing changes.
    TitleRefused(String),
    /// A dismissal was refused or couldn't go (OpenSpec change
    /// `agents-plans`): this text goes to the window's notice line.
    PlanRefused(String),
    /// A clear was refused or couldn't go (OpenSpec change
    /// `agents-clear-rename`): this text goes to the window's notice line.
    ClearRefused(String),
    /// A rewind was refused or couldn't go (OpenSpec change
    /// `agents-air-session-management`): this text goes to the window's
    /// notice line.
    RewindRefused(String),
    /// A fork was refused or couldn't go (OpenSpec change
    /// `agents-air-session-management`): this text goes to the window's
    /// notice line.
    ForkRefused(String),
    /// `Send now` was refused or couldn't go (OpenSpec change
    /// `agents-prompt-ghost-text-send-now`): this text goes to the window's
    /// notice line, and the row is as it was.
    SendNowRefused(String),
    /// A change of Remote Control was refused or couldn't go (OpenSpec
    /// change `agents-remote-control`): this text goes to the window's
    /// notice line, and the button is as it was.
    RemoteRefused(String),
    /// The permission rules, or a pause of them, were refused or couldn't go
    /// (OpenSpec change `agents-permission-rules`): this text goes to the
    /// window's notice line, and the button is as it was.
    RulesRefused(String),
    /// A palette's archive or rename was answered: the palette is told
    /// what it asked and the outcome, the server's words on a refusal.
    Tidied(Tidy, Result<(), String>),
    /// A watch was refused (OpenSpec change `agents-air-background-work`):
    /// the zone went back to the main conversation, so the entity drops
    /// the watched copy; the notice line says why.
    Unwatched,
    /// A subagent's answer, a task's stop or a goal's action was refused
    /// or couldn't go (OpenSpec change `agents-air-background-work`): this
    /// text goes to the window's notice line.
    BackgroundRefused(String),
    /// The input is left as it is.
    Nothing,
}

impl ChatModel {
    /// Whether the agent needs a login the zone can't run, so an early
    /// prompt held for it would never go ([`ChatModel::settle_early`]'s
    /// rule for a login).
    fn login_strands(&self) -> bool {
        matches!(self.session.phase(), AgentPhase::Live(AgentState::LoginRequired { .. })) && !self.logins_usable()
    }

    /// Settles a prompt whose answer was lost with the link: as
    /// `decided`, else from the entries, window and slot the zone now
    /// holds ([`taken`]).
    pub(super) fn settle_uncertain(&mut self, uncertain: Uncertain, decided: Option<Taken>) -> Replied {
        let Uncertain { sent, first } = uncertain;
        let taken = decided.unwrap_or_else(|| taken(&sent, self.list.entries(), self.pages.window(), self.session.slot()));
        match taken {
            Taken::Yes => self.ahead_taken(),
            Taken::No | Taken::CantTell => drop(self.forget_enter()),
        }
        let draft = |text: String| if first { Replied::SetDraft(text) } else { Replied::Nothing };
        match taken {
            Taken::Yes => {
                self.refusal = None;
                if first {
                    Replied::Nothing
                } else {
                    self.outbox.prompt_taken(&sent.attachments);
                    Replied::Taken
                }
            }
            Taken::No => {
                self.refusal = Some(PROMPT_NOT_TAKEN.into());
                draft(sent.text)
            }
            Taken::CantTell => {
                self.refusal = Some(PROMPT_MAYBE_TAKEN.into());
                draft(sent.text)
            }
        }
    }

    /// A prompt is on its way, or its answer was lost with the link and the
    /// replay hasn't said whether it arrived.
    pub(super) fn in_flight(&self) -> bool {
        self.ledger.uncertain() || self.ledger.holds(Sent::is_prompt)
    }

    /// What the ledger records for the predicted prompt `text` sent from
    /// its button: no attachments, the draft's staying where they are.
    pub fn suggested_prompt(&self, text: impl Into<String>) -> Sent {
        Sent::Suggested(PromptSent { text: text.into(), attachments: Vec::new(), after: self.list.entries().last().map(|(id, _)| *id) })
    }

    /// A request went out as `request`.
    pub fn sent(&mut self, request: RequestId, sent: Sent) {
        if sent == Sent::Clear {
            self.clear = ClearProgress::Asked;
            self.refresh_completion();
        }
        self.ledger.sent(request, sent);
    }

    /// What the ledger records for prompt `text` (the launch's `first`, or
    /// a typed one): the newest entry the zone holds now, which the replay
    /// is searched after if its answer is lost (decision 5).
    pub fn sent_prompt(&self, text: impl Into<String>, first: bool) -> Sent {
        // A launch's first prompt has none: `-p` takes no attachments. A
        // typed one has those its send started with.
        let attachments = if first { Vec::new() } else { self.outbox.carried().to_vec() };
        let sent = PromptSent { text: text.into(), attachments, after: self.list.entries().last().map(|(id, _)| *id) };
        if first { Sent::FirstPrompt(sent) } else { Sent::Prompt(sent) }
    }

    /// The server answered `request`: a prompt accepted empties the input;
    /// a refusal is shown beside it, and a refused first prompt becomes
    /// the draft. A prompt whose answer was lost with the link waits for
    /// the reconnect's replay ([`Absorbed::replied`]).
    pub fn replied(&mut self, request: RequestId, outcome: Result<(), ReplyError>) -> Replied {
        let Some(sent) = self.ledger.take(request) else { return Replied::Nothing };
        if sent == Sent::Fetch {
            self.pages.fetched(outcome);
            return Replied::Nothing;
        }
        if let Sent::ThreadFetch(thread) = sent {
            self.subagent_fetched(thread, outcome);
            return Replied::Nothing;
        }
        self.answered(sent, outcome)
    }

    /// A request couldn't go, for `why` (decision 1's table): one that
    /// meets a session still being set up is held, never refused; one whose
    /// session is gone is refused with [`UNSENT`], a first prompt becoming
    /// the draft; a fetch with the link down fails with [`LINK_DOWN`].
    pub fn not_sent(&mut self, sent: Sent, why: NotSent) -> Replied {
        let text = match why {
            NotSent::Starting => return self.held_back(sent),
            // Only a file search is ever not offered, and the mention
            // model takes its outcome, never the ledger.
            NotSent::Gone | NotSent::NotOffered => UNSENT,
            NotSent::LinkDown => LINK_DOWN,
        };
        match sent {
            Sent::Fetch => {
                self.pages.failed(text.into());
                Replied::Nothing
            }
            // A set that couldn't go is said beside the input, as any
            // request's (`agents-commands` decision 9); the server's
            // refusals go to the notice line.
            Sent::SetOption { .. } => {
                self.refusal = Some(text.into());
                Replied::Nothing
            }
            // The send ends, the draft kept.
            Sent::Upload => {
                self.upload_failed(text.into());
                Replied::Nothing
            }
            // The row closes again, with why beside the input.
            Sent::Read { entry, index } => {
                self.row_closed(entry, index);
                self.refusal = Some(text.into());
                Replied::Nothing
            }
            // The tab reads the new name already; the agent's conversation
            // keeps its own (`agents-session-info` decision 8).
            Sent::SetTitle => Replied::Nothing,
            // The plan stays, and the notice line says why.
            Sent::DismissPlan => Replied::PlanRefused(format!("{PLAN_NOT_DISMISSED}: {text}")),
            // The next link is given them again.
            Sent::Rules => Replied::Nothing,
            Sent::Clear | Sent::Rewind { .. } | Sent::Fork | Sent::SendNow | Sent::RemoteControl | Sent::RulesPause | Sent::Tidy(_) => {
                self.answered(sent, Err(ReplyError::Failed(text.into())))
            }
            // A watch with the link down is sent again after the
            // reconnect's replay ([`ChatModel::rewatch`]); one that can't
            // go at all takes the zone back to main.
            Sent::Watch(_) if why == NotSent::LinkDown => Replied::Nothing,
            Sent::Watch(_) => self.answered(sent, Err(ReplyError::Failed(text.into()))),
            Sent::ThreadFetch(thread) => {
                self.subagent_fetch_failed(thread, text.into());
                Replied::Nothing
            }
            Sent::AnswerIn | Sent::StopTask { .. } | Sent::Goal(_) => {
                self.answered(sent, Err(ReplyError::Failed(text.into())))
            }
            Sent::Prompt(_)
            | Sent::FirstPrompt(_)
            | Sent::Resend
            | Sent::Unqueue
            | Sent::Answer(_)
            | Sent::Reply(_)
            | Sent::Restart { .. }
            | Sent::Login
            | Sent::List(_)
            | Sent::Choose
            | Sent::Suggested(_)
            | Sent::Retry => self.answered(sent, Err(ReplyError::Failed(text.into()))),
        }
    }

    /// A request that met a session still being set up: nothing recorded
    /// and nothing refused. A first prompt waits again, and a launch's list
    /// is asked again once the session runs; the palette is told the agent
    /// is still starting.
    fn held_back(&mut self, sent: Sent) -> Replied {
        match sent {
            Sent::FirstPrompt(PromptSent { text, .. }) => match FirstPrompt::new(text.clone()) {
                Ok(first) => {
                    self.early = Early::Launch(first);
                    Replied::Nothing
                }
                // Never: it was one. Kept as the draft rather than lost.
                Err(_) => Replied::SetDraft(text),
            },
            Sent::List(ListFor::Palette) => Replied::Listed(ListDone::Palette(Err(STARTING.into()))),
            Sent::List(ListFor::Latest) => {
                self.choosing.relaunch(LaunchChoice::Last);
                Replied::Nothing
            }
            Sent::Read { entry, index } => {
                self.row_closed(entry, index);
                Replied::Nothing
            }
            Sent::Prompt(_)
            | Sent::Resend
            | Sent::Unqueue
            | Sent::Answer(_)
            | Sent::Reply(_)
            | Sent::Restart { .. }
            | Sent::Login
            | Sent::Fetch
            | Sent::Choose
            | Sent::SetOption { .. }
            | Sent::SetTitle
            | Sent::DismissPlan
            | Sent::Suggested(_)
            | Sent::Retry => Replied::Nothing,
            // Nothing is under way, and nothing was cut: the message
            // offers Rewind again once the session runs; nothing was
            // forked either.
            Sent::Rewind { .. } | Sent::Fork => Replied::Nothing,
            // The message stays queued, which says it plainly; the press
            // can be made again once the session runs.
            Sent::SendNow => Replied::Nothing,
            // No button shows before the agent offers its commands.
            Sent::RemoteControl => Replied::Nothing,
            // The start gives the rules, and no button shows before.
            Sent::Rules | Sent::RulesPause => Replied::Nothing,
            // No subagent shows before the session runs, and none has a
            // request, a task or a goal to act on.
            Sent::Watch(_) | Sent::ThreadFetch(_) | Sent::AnswerIn | Sent::StopTask { .. } | Sent::Goal(_) => Replied::Nothing,
            // The palette says why, as for a refusal.
            Sent::Tidy(tidy) => Replied::Tidied(tidy, Err(STARTING.into())),
            // Nothing is under way: `/clear` can be sent again once the
            // session runs.
            Sent::Clear => {
                self.clear = ClearProgress::None;
                self.drop_clear_start();
                Replied::Nothing
            }
            // The send ends, refusing nothing: the draft stays to send
            // again once the session runs.
            Sent::Upload => {
                self.outbox.end_send();
                self.handed_answered();
                self.forget_enter();
                Replied::Nothing
            }
        }
    }

    /// An `AGENT_RESTART` that couldn't go, for `why`: as [`Self::not_sent`]
    /// says for a restart. Nothing was recorded for it ([`Self::restarting`]
    /// comes only once one went), so the agent shown stays as it is.
    pub fn restart_not_sent(&mut self, why: NotSent) -> Replied {
        let was = match self.session.phase() {
            AgentPhase::Live(state) => state.clone(),
            AgentPhase::Connecting | AgentPhase::NotStarted(_) | AgentPhase::Lost { .. } | AgentPhase::Broken { .. } => {
                AgentState::starting()
            }
        };
        self.not_sent(Sent::Restart { was }, why)
    }

    /// A cancel, or Cancel login, that couldn't go, for `why` (decision 1's
    /// table): nothing while the session is still being set up; once it is
    /// gone, said beside the prompt input.
    pub fn cancel_not_sent(&mut self, why: NotSent) {
        match why {
            NotSent::Starting => {}
            NotSent::Gone | NotSent::NotOffered => self.server_note(UNSENT),
            NotSent::LinkDown => self.server_note(LINK_DOWN),
        }
    }

    /// The terminal server's word about the session that answers no request
    /// (a refused cancel): shown beside the prompt input, as a refusal.
    pub fn server_note(&mut self, text: impl Into<String>) {
        self.refusal = Some(text.into());
    }

    /// The prompt handed over from `early` was answered, or its send
    /// ended: nothing is held for it any more.
    pub(super) fn handed_answered(&mut self) {
        if matches!(self.early, Early::Handed(_)) {
            self.early = Early::None;
            self.outbox.forget_submitted();
        }
    }

    /// `sent`'s answer; a prompt's is also the word an enter remembered
    /// behind it waits for.
    fn answered(&mut self, sent: Sent, outcome: Result<(), ReplyError>) -> Replied {
        if !sent.is_prompt() {
            return self.apply_answer(sent, outcome);
        }
        if outcome.is_ok() {
            self.ahead_taken();
            return self.apply_answer(sent, outcome);
        }
        // Forgotten first: the reason shown after it is the refusal's.
        let forgot = self.forget_enter();
        let replied = self.apply_answer(sent, outcome);
        if forgot {
            self.said_if_held_again();
        }
        replied
    }

    fn apply_answer(&mut self, sent: Sent, outcome: Result<(), ReplyError>) -> Replied {
        // A prompt whose answer was lost: the reconnect's replay says.
        let outcome = match (sent, outcome) {
            (Sent::Prompt(sent), Err(ReplyError::Unanswered(_))) => {
                self.handed_answered();
                self.ledger.set_uncertain(sent, false);
                return Replied::Nothing;
            }
            (Sent::FirstPrompt(sent), Err(ReplyError::Unanswered(_))) => {
                self.handed_answered();
                self.ledger.set_uncertain(sent, true);
                return Replied::Nothing;
            }
            // The core may have sent the message: the replay shows the
            // slot as it is, or the message in the log (OpenSpec change
            // `agents-prompt-ghost-text-send-now`, decision 8).
            (Sent::SendNow, Err(ReplyError::Unanswered(_))) => return Replied::Nothing,
            // So may the agent have been asked: the replay has the state.
            (Sent::RemoteControl, Err(ReplyError::Unanswered(_))) => return Replied::Nothing,
            // And the rules' state, given again on the next link.
            (Sent::Rules | Sent::RulesPause, Err(ReplyError::Unanswered(_))) => return Replied::Nothing,
            (sent, outcome) => (sent, outcome.map_err(|why| why.text().to_string())),
        };
        match outcome {
            (Sent::Prompt(sent), Ok(())) => {
                self.handed_answered();
                self.refusal = None;
                self.outbox.prompt_taken(&sent.attachments);
                Replied::Taken
            }
            // From an older core, whose agent wasn't ready, or refused
            // because the agent asked for a login meanwhile: held again, to
            // be handed over at the next change (`agents-fast-start`,
            // decision 6; issue #215). A login the zone can't run leaves it
            // in the input with the reason.
            (Sent::Prompt(PromptSent { text, .. }), Err(why))
                if holds_again(&why) && self.early == Early::Handed(Origin::Typed) =>
            {
                if self.login_strands() {
                    self.early = Early::None;
                    self.outbox.forget_submitted();
                    self.refusal = Some(why);
                } else {
                    self.early = Early::Typed(text);
                    self.drop_held_if_empty();
                }
                Replied::Nothing
            }
            // The upload was kept: the send's next step (OpenSpec change
            // `agents-prompt-images`, decision 6).
            (Sent::Upload, Ok(())) => self.uploaded().map_or(Replied::Nothing, Replied::Send),
            (Sent::Upload, Err(why)) => {
                self.upload_failed(why);
                Replied::Nothing
            }
            // Its bytes come as `ATTACHMENT`; an `OK` answers none.
            (Sent::Read { .. }, Ok(())) => Replied::Nothing,
            (Sent::Read { entry, index }, Err(_)) => {
                self.row_refused(entry, index);
                Replied::Nothing
            }
            // Taken: the server may hold it while the agent starts, which
            // a login the zone can't run would strand. The queue event and
            // the login demand may both have been heard before this answer,
            // when the handover left nothing to settle: so it settles now.
            (Sent::FirstPrompt(PromptSent { text, .. }), Ok(())) => {
                if self.early != Early::Handed(Origin::Launch) {
                    return Replied::Nothing;
                }
                self.early = Early::Queued(text.clone());
                match self.settle_queued(text) {
                    Some(First::Unqueue(text)) => {
                        self.queue = self.queue_now();
                        Replied::Unqueue(text)
                    }
                    Some(First::Send(_) | First::SendTyped(_) | First::Draft(_)) | None => Replied::Nothing,
                }
            }
            (Sent::Resend | Sent::Unqueue | Sent::Answer(_) | Sent::Reply(_) | Sent::Restart { .. } | Sent::Login, Ok(())) => {
                Replied::Nothing
            }
            // Answered through `fetched`, which knows the request.
            (Sent::Fetch, Ok(()) | Err(_)) => Replied::Nothing,
            // A list's page comes as `listed`: an `OK` answers none.
            (Sent::List(_) | Sent::Choose, Ok(())) => Replied::Nothing,
            // The new value comes as the agent's `Options`, never before.
            (Sent::SetOption { .. }, Ok(())) => Replied::Nothing,
            (Sent::SetOption { name }, Err(why)) => {
                Replied::OptionRefused(format!("{name} wasn't changed: {}", without_session(&why)))
            }
            // The title comes as the agent's `Conversation`, never before.
            (Sent::SetTitle, Ok(())) => Replied::Nothing,
            (Sent::SetTitle, Err(why)) => {
                Replied::TitleRefused(format!("the conversation wasn't renamed: {}", without_session(&why)))
            }
            // The plan goes with the server's `PlanRemoved`, never before.
            (Sent::DismissPlan, Ok(())) => Replied::Nothing,
            (Sent::DismissPlan, Err(why)) => {
                Replied::PlanRefused(format!("{PLAN_NOT_DISMISSED}: {}", without_session(&why)))
            }
            (Sent::List(purpose), Err(why)) => Replied::Listed(self.list_refused(purpose, why)),
            (Sent::Choose, Err(why)) => {
                self.refusal = Some(why);
                Replied::Nothing
            }
            (Sent::Login, Err(why)) => {
                self.login.set_note(Some(why));
                Replied::Nothing
            }
            // From an older core, or refused for a login the agent asked
            // for meanwhile: held again, as a typed one is, and shown as
            // queued through the login. A login the zone can't run makes
            // it the draft, as its start would have.
            (Sent::FirstPrompt(PromptSent { text, .. }), Err(why))
                if holds_again(&why) && self.early == Early::Handed(Origin::Launch) =>
            {
                match FirstPrompt::new(text.clone()) {
                    Ok(_) if self.login_strands() => {
                        self.early = Early::None;
                        self.refusal = Some(why);
                        Replied::SetDraft(text)
                    }
                    Ok(first) => {
                        self.early = Early::Launch(first);
                        self.queue = self.queue_now();
                        Replied::Nothing
                    }
                    Err(_) => {
                        self.early = Early::None;
                        Replied::SetDraft(text)
                    }
                }
            }
            (Sent::FirstPrompt(PromptSent { text, .. }), Err(why)) => {
                self.handed_answered();
                self.refusal = Some(why);
                Replied::SetDraft(text)
            }
            // Refused, nothing started: the ended agent shows again, unless
            // the server's events moved it on meanwhile.
            (Sent::Restart { was }, Err(why)) => {
                if *self.session.phase() == AgentPhase::Live(AgentState::starting()) {
                    self.session.set_phase(AgentPhase::Live(was));
                    self.queue = self.queue_now();
                }
                self.refusal = Some(why);
                Replied::Nothing
            }
            (Sent::Prompt(_), Err(why)) => {
                self.handed_answered();
                self.refusal = Some(why);
                Replied::Nothing
            }
            (Sent::Resend | Sent::Unqueue | Sent::Answer(_), Err(why)) => {
                self.refusal = Some(why);
                Replied::Nothing
            }
            // Beside the question's card while it waits (OpenSpec change
            // `agents-form-elicitation`, decision 11).
            (Sent::Reply(entry), Err(why)) => {
                self.reply_refused(entry, why);
                Replied::Nothing
            }
            // The draft is the person's: neither answer touches it.
            (Sent::Suggested(_) | Sent::Retry, Ok(())) => {
                self.refusal = None;
                Replied::Nothing
            }
            (Sent::Suggested(_) | Sent::Retry, Err(why)) => {
                self.refusal = Some(why);
                Replied::Nothing
            }
            // The clear is the server's now; it ends with the cut, or the
            // agent's next settled state.
            (Sent::Clear, Ok(())) => {
                self.clear = ClearProgress::Accepted;
                self.refresh_completion();
                Replied::Nothing
            }
            (Sent::Clear, Err(why)) => {
                self.clear = ClearProgress::None;
                self.drop_clear_start();
                self.refresh_completion();
                Replied::ClearRefused(format!("the conversation wasn't cleared: {}", without_session(&why)))
            }
            // The cut came before the `OK`: the removed message's text goes
            // back into the input when it is empty (decision 4).
            (Sent::Rewind { text, .. }, Ok(())) => {
                super::points::restored_draft(self.input_text(), &text).map_or(Replied::Nothing, Replied::SetDraft)
            }
            (Sent::Rewind { .. }, Err(why)) => Replied::RewindRefused(super::points::rewind_refused(&why)),
            // `AGENT_FORKED` answers a fork ([`ChatModel::forked`]); an
            // `OK` answers none.
            (Sent::Fork, Ok(())) => Replied::Nothing,
            (Sent::Fork, Err(why)) => Replied::ForkRefused(super::points::fork_refused(&why)),
            // The slot's `Sending` came as an event before this `OK`, or
            // comes after it; the answer adds nothing.
            (Sent::SendNow, Ok(())) => Replied::Nothing,
            (Sent::SendNow, Err(why)) => Replied::SendNowRefused(super::queue::send_now_refused(&why)),
            // The state came as an event, or comes.
            (Sent::RemoteControl, Ok(())) => Replied::Nothing,
            (Sent::RemoteControl, Err(why)) => Replied::RemoteRefused(super::remote::remote_refused(&why)),
            (Sent::Rules | Sent::RulesPause, Ok(())) => Replied::Nothing,
            (Sent::Rules | Sent::RulesPause, Err(why)) => Replied::RulesRefused(super::rules::rules_refused(&why)),
            (Sent::Tidy(tidy), outcome) => Replied::Tidied(tidy, outcome.map_err(|why| without_session(&why).to_string())),
            // The page came before the `OK`; an end of a watch answers
            // nothing more.
            (Sent::Watch(_), Ok(())) | (Sent::Watch(None), Err(_)) => Replied::Nothing,
            (Sent::Watch(Some(thread)), Err(why)) => {
                if self.watch_refused(thread, without_session(&why).to_string()) {
                    Replied::Unwatched
                } else {
                    Replied::Nothing
                }
            }
            // Answered through `subagent_fetched`, which knows the thread.
            (Sent::ThreadFetch(_), Ok(()) | Err(_)) => Replied::Nothing,
            // The answer, the task's new state and the goal's new snapshot
            // come as events, never before.
            (Sent::AnswerIn | Sent::StopTask { .. } | Sent::Goal(_), Ok(())) => Replied::Nothing,
            (Sent::AnswerIn, Err(why)) => {
                Replied::BackgroundRefused(format!("the request wasn't answered: {}", without_session(&why)))
            }
            (Sent::StopTask { name }, Err(why)) => {
                Replied::BackgroundRefused(format!("{name} wasn't stopped: {}", without_session(&why)))
            }
            (Sent::Goal(action), Err(why)) => Replied::BackgroundRefused(format!(
                "the goal wasn't {}: {}",
                super::goal::action_done(action),
                without_session(&why)
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::agent::shared::AgentShared;
    use crate::agent::tool::RowState;
    use crate::agent::transcript::{Event, PAGE_BYTES, StopReason};

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    fn prompt(text: &str) -> PromptSent {
        PromptSent { text: text.into(), attachments: Vec::new(), after: None }
    }

    #[test]
    fn an_answer_takes_its_request_once() {
        let mut ledger = Ledger::default();
        ledger.sent(1, Sent::Resend);
        assert_eq!(ledger.get(1), Some(&Sent::Resend));
        assert_eq!(ledger.take(1), Some(Sent::Resend));
        assert_eq!(ledger.take(1), None, "a second answer finds nothing");
        assert_eq!(ledger.get(1), None);
    }

    #[test]
    fn a_reset_forgets_only_the_fetches() {
        let mut ledger = Ledger::default();
        ledger.sent(1, Sent::Fetch);
        ledger.sent(2, Sent::Login);
        ledger.sent(3, Sent::Fetch);
        ledger.forget_fetches();
        assert_eq!(ledger.take(1), None);
        assert_eq!(ledger.take(3), None);
        assert_eq!(ledger.take(2), Some(Sent::Login), "the rest still wait");
    }

    #[test]
    fn holds_finds_a_request_of_a_kind() {
        let mut ledger = Ledger::default();
        assert!(!ledger.holds(|sent| *sent == Sent::Choose));
        ledger.sent(4, Sent::Choose);
        assert!(ledger.holds(|sent| *sent == Sent::Choose));
        assert!(!ledger.holds(|sent| *sent == Sent::Fetch));
        ledger.forget();
        assert!(!ledger.holds(|sent| *sent == Sent::Choose), "a new session's ledger is empty");
    }

    #[test]
    fn an_uncertain_prompt_is_settled_once() {
        let mut ledger = Ledger::default();
        assert!(!ledger.uncertain());
        ledger.set_uncertain(prompt("hi"), true);
        assert!(ledger.uncertain());
        assert_eq!(ledger.take_uncertain(), Some(Uncertain { sent: prompt("hi"), first: true }));
        assert!(!ledger.uncertain());
        assert_eq!(ledger.take_uncertain(), None, "settled once");
    }

    /// A request that couldn't go because its session is gone is answered
    /// as a refusal: a prompt's draft stays, a first prompt becomes the
    /// draft; a server's note is shown the same way.
    #[test]
    fn an_unsent_request_is_refused_and_a_first_prompt_becomes_the_draft() {
        let mut zone = Zone::ready();
        let prompt = zone.model.sent_prompt("go", false);
        assert_eq!(zone.model.not_sent(prompt, NotSent::Gone), Replied::Nothing);
        assert_eq!(zone.model.refusal(), Some(UNSENT));
        let first = zone.model.sent_prompt("go", true);
        assert_eq!(zone.model.not_sent(first, NotSent::Gone), Replied::SetDraft("go".into()));
        assert_eq!(zone.model.not_sent(Sent::Resend, NotSent::Gone), Replied::Nothing);
        zone.model.server_note("the terminal server: no turn is running");
        assert_eq!(zone.model.refusal(), Some("the terminal server: no turn is running"));
        assert_eq!(zone.model.prompt_status(), PromptStatus::Ready, "nothing is in flight");
    }

    // --- OpenSpec change `agents-client-state-fixes` ---------------------

    /// D-4: a prompt whose answer was lost with the link, found in the
    /// reconnect's replay, was taken: no refusal, and the input empties.
    #[test]
    fn a_prompt_lost_with_the_link_and_found_in_the_replay_clears_its_draft() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("hi")), added(2, agent("Hello!"))]);
        zone.model.sent(7, zone.model.sent_prompt("next", false));
        let replied = zone.model.replied(7, Err(ReplyError::Unanswered("the terminal server went away (the relay ended)".into())));
        assert_eq!((replied, zone.model.refusal()), (Replied::Nothing, None), "not refused yet");
        zone.model.set_link(Link::Reconnecting);
        zone.model.set_link(Link::Up);
        let absorbed = zone.replay(&[ready(), added(1, user("hi")), added(2, agent("Hello!")), added(3, user("next"))]);
        assert_eq!(zone.model.refusal(), None);
        assert_eq!(absorbed.replied, Some(Replied::Taken));
        assert_eq!(zone.model.prompt_status(), PromptStatus::Ready, "settled");
    }

    /// D-6: a new conversation in the zone forgets the old thoughts'
    /// toggles and closes the old call's sheet: the new log's entries at
    /// the same ids are drawn afresh.
    #[test]
    fn a_new_conversation_forgets_the_old_rows_and_thoughts() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), turn(TurnState::Working), added(2, thought("hmm"))]);
        assert!(zone.model.thought_open(EntryId(2)), "the streaming thought opens on its own");
        zone.model.toggle_thought(EntryId(2));
        assert!(!zone.model.thought_open(EntryId(2)), "closed by hand");
        zone.feed(&[added(3, in_progress("c1", vec![diff_item("/p/a.rs")])), tool_completed(3)]);
        zone.feed(&[turn(TurnState::Ended { stop: StopReason::EndTurn })]);
        // The thought and the call's step group, opened (`agents-tool-steps`).
        zone.model.toggle_steps();
        assert_eq!(row(&zone.model, 3).0, RowState::Closed);
        assert!(zone.model.open_sheet(ZoneSheet::Tool { entry: EntryId(3) }), "its sheet opened");

        zone.model.respawning();
        zone.shared = AgentShared::new();
        zone.shared.start_over();
        zone.feed(&[ready(), added(1, user("again")), turn(TurnState::Working), added(2, thought("thinking"))]);
        assert!(zone.model.thought_open(EntryId(2)), "the new streaming thought is open");
        assert_eq!(zone.model.sheet(), ZoneSheet::Closed, "the old call's sheet closed");
        zone.feed(&[added(3, in_progress("c9", vec![diff_item("/p/b.rs")])), tool_completed(3)]);
        assert_eq!(row(&zone.model, 3).0, RowState::Closed);
        assert_eq!(zone.model.sheet(), ZoneSheet::Closed, "the new call at its id opens nothing");
        assert_drawn_afresh(&zone.model);
    }

    /// D-7: a respawn that doesn't start leaves no fetch loading.
    #[test]
    fn a_respawn_that_doesnt_start_leaves_no_fetch_loading() {
        let server = long_log(40);
        let mut zone = paged(&server);
        zone.model.fetching(5);
        assert!(matches!(zone.model.earlier(), Earlier::Loading { .. }));
        zone.model.respawning();
        zone.model.not_started(StartFailure::NoServer("no helper".into()));
        assert!(!matches!(zone.model.earlier(), Earlier::Loading { .. }), "{:?}", zone.model.earlier());
    }

    /// D-10: in one batch of changes, a replay of an idle ready agent, then
    /// a live permission: its notice is raised.
    #[test]
    fn a_live_permission_after_a_replay_raises_its_notice() {
        let mut zone = Zone::ready();
        zone.model.set_link(Link::Reconnecting);
        zone.shared.replay_start();
        let replayed = [ready(), added(1, user("go")), added(2, agent("done")), turn(TurnState::Ended { stop: StopReason::EndTurn })];
        zone.shared.apply(&replayed.iter().map(Event::to_value).collect::<Vec<_>>()).unwrap();
        zone.shared.replay_end();
        let live = [added(3, user("more")), turn(TurnState::Working), added(4, permission("Run ls")), turn(TurnState::Blocked)];
        zone.shared.apply(&live.iter().map(Event::to_value).collect::<Vec<_>>()).unwrap();
        zone.model.set_link(Link::Up);
        let absorbed = zone.absorb();
        assert_eq!(absorbed.status, Some(Some(State::Blocked)));
        assert!(absorbed.notice.is_some(), "the live permission is announced");
    }

    /// D-10: a first prompt, a replay showing the agent starting, then a
    /// live `Ready` in the same batch: the prompt is sent.
    #[test]
    fn a_live_ready_after_a_replay_sends_the_first_prompt() {
        let mut zone = Zone::new(Some("run the tests"));
        zone.shared.replay_start();
        zone.shared.apply(&[agent_state(AgentState::starting()).to_value()]).unwrap();
        zone.shared.replay_end();
        zone.shared.apply(&[ready().to_value()]).unwrap();
        assert_eq!(zone.absorb().first, Some(First::Send("run the tests".into())));
    }

    // Section 3: the session handle (decisions 1 and 2).

    /// D-1: the agent is ready before the session's thread hands over the
    /// session; the first prompt goes only once it runs.
    #[test]
    fn a_first_prompt_waits_for_the_session_to_run() {
        let mut zone = Zone::starting(Some("run the tests"));
        assert_eq!(zone.feed(&[ready()]).first, None, "the session isn't running yet");
        assert_eq!(zone.model.session_running().first, Some(First::Send("run the tests".into())));
        assert_eq!(zone.feed(&[ready()]).first, None, "once");
    }

    #[test]
    fn the_input_says_connecting_until_the_session_runs() {
        let mut zone = Zone::starting(None);
        zone.feed(&[ready()]);
        assert_eq!(zone.model.prompt_status(), PromptStatus::Starting);
        assert_eq!(zone.model.submit("hi", false), Submit::Held, "kept until the session runs");
        assert!(!zone.model.can_choose());
        assert_eq!(zone.model.session_running().first, Some(First::SendTyped("hi".into())));
        assert_eq!(zone.model.prompt_status(), PromptStatus::Ready);
        zone.model.sent(1, zone.model.sent_prompt("hi", false));
        zone.model.replied(1, Ok(()));
        zone.model.respawning();
        zone.feed(&[ready()]);
        assert_eq!(zone.model.prompt_status(), PromptStatus::Starting, "a respawn starts again");
    }

    /// Decision 1's table, one row per cell.
    #[test]
    fn each_request_that_isnt_sent_does_what_its_case_says() {
        // Starting: nothing is refused.
        let mut zone = Zone::starting(Some("go"));
        let prompt = zone.model.sent_prompt("hi", false);
        assert_eq!(zone.model.not_sent(prompt, NotSent::Starting), Replied::Nothing);
        assert_eq!(zone.model.refusal(), None);
        zone.feed(&[ready()]);
        zone.model.session_running();
        let first = zone.model.sent_prompt("go", true);
        assert_eq!(zone.model.not_sent(first, NotSent::Starting), Replied::Nothing, "it waits again");
        assert_eq!(zone.model.refusal(), None);
        assert_eq!(zone.feed(&[ready()]).first, Some(First::Send("go".into())), "and goes on the next change");
        assert_eq!(
            zone.model.not_sent(Sent::List(ListFor::Palette), NotSent::Starting),
            Replied::Listed(ListDone::Palette(Err(STARTING.into())))
        );
        for sent in [Sent::Resend, Sent::Unqueue, Sent::Answer(EntryId(1)), Sent::Reply(EntryId(1)), Sent::Login, Sent::Choose, Sent::SetOption { name: "Model".into() }] {
            assert_eq!(zone.model.not_sent(sent.clone(), NotSent::Starting), Replied::Nothing, "{sent:?}");
            assert_eq!(zone.model.refusal(), None, "{sent:?}");
        }
        let mut last =
            Zone { shared: AgentShared::new(), model: ChatModel::choosing("Fake", None, Some(LaunchChoice::Last), "~/src/app") };
        last.model.session_running();
        assert_eq!(last.feed(&[choosing(None)]).choosing, Some(OnChoosing::ListLatest));
        assert_eq!(last.model.not_sent(Sent::List(ListFor::Latest), NotSent::Starting), Replied::Nothing);
        assert_eq!(last.feed(&[choosing(None)]).choosing, Some(OnChoosing::ListLatest), "asked again");
        let server = long_log(40);
        let mut paged_zone = paged(&server);
        let before = paged_zone.model.earlier();
        assert_eq!(paged_zone.model.not_sent(Sent::Fetch, NotSent::Starting), Replied::Nothing);
        assert_eq!(paged_zone.model.earlier(), before, "a fetch waits for the row");

        // Gone: refused with UNSENT, a first prompt becoming the draft.
        let mut gone = Zone::ready();
        let first = gone.model.sent_prompt("go", true);
        assert_eq!(gone.model.not_sent(first, NotSent::Gone), Replied::SetDraft("go".into()));
        assert_eq!(gone.model.refusal(), Some(UNSENT));
        let Earlier::Available { count } = before else { panic!("{before:?}") };
        paged_zone.model.not_sent(Sent::Fetch, NotSent::Gone);
        assert_eq!(paged_zone.model.earlier(), Earlier::Failed { count, why: UNSENT.into() });

        // LinkDown: a fetch fails with it, and the rest are refused with it.
        let mut down = paged(&server);
        down.model.not_sent(Sent::Fetch, NotSent::LinkDown);
        assert_eq!(down.model.earlier(), Earlier::Failed { count, why: LINK_DOWN.into() });
        let prompt = down.model.sent_prompt("hi", false);
        assert_eq!(down.model.not_sent(prompt, NotSent::LinkDown), Replied::Nothing);
        assert_eq!(down.model.refusal(), Some(LINK_DOWN));
    }

    // Section 3: a prompt whose answer was lost (decision 5).

    /// Sends prompt `text` from `zone` and loses its answer with the link,
    /// which then comes back.
    fn lose_prompt(zone: &mut Zone, text: &str, first: bool) {
        zone.model.sent(7, zone.model.sent_prompt(text, first));
        let replied = zone.model.replied(7, Err(ReplyError::Unanswered("the terminal server went away".into())));
        assert_eq!((replied, zone.model.refusal()), (Replied::Nothing, None), "not refused yet");
        assert_eq!(zone.model.prompt_status(), PromptStatus::Submitted, "still in flight");
        zone.model.set_link(Link::Reconnecting);
        zone.model.set_link(Link::Up);
    }

    #[test]
    fn a_prompt_lost_with_the_link_and_queued_in_the_slot_clears_its_draft() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("hi")), turn(TurnState::Working)]);
        lose_prompt(&mut zone, "next", false);
        let absorbed = zone.replay(&[ready(), added(1, user("hi")), turn(TurnState::Working), queue(Slot::waiting("next"))]);
        assert_eq!((absorbed.replied, zone.model.refusal()), (Some(Replied::Taken), None));
    }

    #[test]
    fn a_prompt_lost_with_the_link_and_missing_from_the_replay_is_refused_then() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("hi")), added(2, agent("Hello!"))]);
        lose_prompt(&mut zone, "next", false);
        let absorbed = zone.replay(&[ready(), added(1, user("hi")), added(2, agent("Hello!"))]);
        assert_eq!((absorbed.replied, zone.model.refusal()), (Some(Replied::Nothing), Some(PROMPT_NOT_TAKEN)));
        assert_eq!(zone.model.prompt_status(), PromptStatus::Ready, "settled");
        assert_eq!(zone.feed(&[added(3, agent("more"))]).replied, None, "once");
    }

    /// The user's entry, wherever it went, would be before the replayed
    /// page: the zone can't tell.
    #[test]
    fn a_prompt_lost_with_the_link_past_the_replayed_page_may_have_been_sent() {
        let mut server = long_log(40);
        let mut zone = paged(&server);
        lose_prompt(&mut zone, "next", false);
        for id in 42..=81 {
            server.apply(&added(id, agent(&format!("**{id}** {}", "y".repeat(20 * 1024))))).unwrap();
        }
        let absorbed = zone.replay(&server.page(PAGE_BYTES));
        assert!(zone.shared.transcript().window().is_some_and(|window| window.from.0 > 42));
        assert_eq!((absorbed.replied, zone.model.refusal()), (Some(Replied::Nothing), Some(PROMPT_MAYBE_TAKEN)));
    }

    /// The reducer cleans a prompt's text before logging it; the search
    /// matches the cleaned text.
    #[test]
    fn a_cleaned_prompt_is_found_in_the_replay() {
        let mut zone = Zone::ready();
        lose_prompt(&mut zone, "ring \u{7} me", false);
        let absorbed = zone.replay(&[ready(), added(1, user(&crate::agent::transcript::clean("ring \u{7} me")))]);
        assert_eq!((absorbed.replied, zone.model.refusal()), (Some(Replied::Taken), None));
    }

    #[test]
    fn a_first_prompt_lost_with_the_link_becomes_the_draft_only_when_not_taken() {
        let mut taken = Zone::new(Some("go"));
        assert_eq!(taken.feed(&[ready()]).first, Some(First::Send("go".into())));
        lose_prompt(&mut taken, "go", true);
        let absorbed = taken.replay(&[ready(), added(1, user("go"))]);
        assert_eq!((absorbed.replied, taken.model.refusal()), (Some(Replied::Nothing), None));

        let mut lost = Zone::new(Some("go"));
        lost.feed(&[ready()]);
        lose_prompt(&mut lost, "go", true);
        let absorbed = lost.replay(&[ready()]);
        assert_eq!((absorbed.replied, lost.model.refusal()), (Some(Replied::SetDraft("go".into())), Some(PROMPT_NOT_TAKEN)));

        // Nothing will replay: the zone can't tell, and the text is kept.
        let mut ended = Zone::new(Some("go"));
        ended.feed(&[ready()]);
        lose_prompt(&mut ended, "go", true);
        let absorbed = ended.model.lost("the holder went away");
        assert_eq!((absorbed.replied, ended.model.refusal()), (Some(Replied::SetDraft("go".into())), Some(PROMPT_MAYBE_TAKEN)));
    }

    #[test]
    fn a_failed_reply_is_still_a_refusal_at_once() {
        let mut zone = Zone::ready();
        zone.model.sent(7, zone.model.sent_prompt("next", false));
        assert_eq!(zone.model.replied(7, Err(ReplyError::Failed("the agent isn't ready".into()))), Replied::Nothing);
        assert_eq!(zone.model.refusal(), Some("the agent isn't ready"));
        assert_eq!(zone.model.prompt_status(), PromptStatus::Ready, "nothing waits");
        assert_eq!(zone.replay(&[ready()]).replied, None);
        zone.model.sent(8, zone.model.sent_prompt("go", true));
        assert_eq!(zone.model.replied(8, Err(ReplyError::Failed("no".into()))), Replied::SetDraft("go".into()));
    }

    // --- OpenSpec change `agents-air-extensions` -------------------------

    /// A prompt the zone sends on its own (a `/rename`'s) leaves the draft:
    /// its answer never touches it, and a refusal shows beside the input.
    #[test]
    fn a_suggested_prompt_leaves_the_draft_and_shows_a_refusal() {
        let mut zone = Zone::ready();
        let sent = zone.model.suggested_prompt("Run the tests");
        zone.model.sent(3, sent);
        assert_eq!(zone.model.replied(3, Ok(())), Replied::Nothing, "the draft stays");
        assert_eq!(zone.model.refusal(), None);
        zone.model.sent(4, zone.model.suggested_prompt("Run the tests"));
        assert_eq!(zone.model.replied(4, Err(ReplyError::Failed("busy".into()))), Replied::Nothing);
        assert_eq!(zone.model.refusal(), Some("busy"));
        assert_eq!(zone.model.not_sent(zone.model.suggested_prompt("x"), NotSent::Gone), Replied::Nothing);
        assert_eq!(zone.model.refusal(), Some(UNSENT));
    }

    /// Decision 7: a retry's answer changes no draft; a refusal shows
    /// beside the input, and an acceptance clears it.
    #[test]
    fn a_retrys_answer_shows_only_a_refusal() {
        let mut zone = Zone::ready();
        zone.model.sent(5, Sent::Retry);
        assert_eq!(zone.model.replied(5, Err(ReplyError::Failed("entry 9 isn't a prompt".into()))), Replied::Nothing);
        assert_eq!(zone.model.refusal(), Some("entry 9 isn't a prompt"));
        zone.model.sent(6, Sent::Retry);
        assert_eq!(zone.model.replied(6, Ok(())), Replied::Nothing);
        assert_eq!(zone.model.refusal(), None);
    }

    // --- OpenSpec change `agents-air-background-work` --------------------

    /// Group 6: an answer in a subagent, a task's stop and a goal's action
    /// change nothing when taken; refused, each goes to the window's notice
    /// line with the core's words, the session's prefix left out, and the
    /// zone's own line says nothing.
    #[test]
    fn a_refused_background_request_is_a_notice_line_refusal() {
        use crate::agent::transcript::GoalAction;
        let mut zone = Zone::ready();
        let failed = |text: &str| Err(ReplyError::Failed(format!("session 1: {text}")));
        for (request, sent) in [(1, Sent::AnswerIn), (2, Sent::StopTask { name: "build".into() }), (3, Sent::Goal(GoalAction::Clear))] {
            zone.model.sent(request, sent);
            assert_eq!(zone.model.replied(request, Ok(())), Replied::Nothing);
        }
        zone.model.sent(4, Sent::AnswerIn);
        assert_eq!(
            zone.model.replied(4, failed("the request is gone")),
            Replied::BackgroundRefused("the request wasn't answered: the request is gone".into())
        );
        zone.model.sent(5, Sent::StopTask { name: "build".into() });
        assert_eq!(
            zone.model.replied(5, failed("it ended")),
            Replied::BackgroundRefused("build wasn't stopped: it ended".into())
        );
        for (action, done) in [(GoalAction::Pause, "paused"), (GoalAction::Resume, "resumed"), (GoalAction::Clear, "cleared")] {
            zone.model.sent(6, Sent::Goal(action));
            assert_eq!(
                zone.model.replied(6, failed("no goal")),
                Replied::BackgroundRefused(format!("the goal wasn't {done}: no goal"))
            );
        }
        assert_eq!(zone.model.refusal(), None, "the zone's own line says nothing");
    }
}
