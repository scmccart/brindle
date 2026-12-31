//! The chat model of an agent zone (design.md decision 8): what the zone
//! shows and decides, on the UI thread, from the transcript the reader
//! thread folds ([`crate::agent::shared`]) and the session's life events.
//!
//! GPUI-free: plain values in, plain values out (`fcis R1`, `R5`); the
//! blocks hold `SharedString`s so the view draws them without copying.
//! The view owns the prompt input's text: nothing here writes it, apart
//! from a launch's first prompt left as a draft when it can't be sent
//! ([`First::Draft`]) and a refused send's text put back
//! ([`Replied::SetDraft`], [`Replied::Unqueue`]); nothing from the queue slot ever reaches it.


use crate::FirstPrompt;
use crate::agent::commands::Completion;
use crate::agent::login::AgentCommand;
use crate::agent::shared::StatusFrom;
use crate::agent::transcript::{AgentState, Entry, EntryId, SessionOption, SlashCommand, TurnState};
use brindle_term_core::status::State;

use attention::AgentNotice;
use list::ChatList;
use list::blocks;
use choosing::Choosing;
use list::facts::Rows;
#[cfg(test)]
use crate::agent::transcript::Transcript;
#[cfg(test)]
use list::blocks::render_entry;
use ledger::Ledger;
use login::Login;
use notices::Details;
use paging::Pages;
use phase::Session;
// The tests name these through `super::*`, as they did while the model
// held the session's facts itself.
#[cfg(test)]
use crate::agent::transcript::{Activity, AgentTurn, Conversation, Slot, Window};
#[cfg(test)]
use phase::SessionLife;
use behind::Behind;
use prompt::Early;

mod asks;
mod attach;
mod attention;
mod background;
mod behind;
mod change;
mod children;
mod choosing;
mod code;
pub mod downloads;
mod dump;
mod failure;
mod git;
mod goal;
mod ledger;
mod limits;
mod list;
mod login;
mod notices;
mod mention;
mod options;
mod paging;
mod phase;
pub mod pictures;
mod plan;
mod points;
mod prompt;
mod prompt_list;
mod queue;
mod question;
mod quota;
mod recovery;
mod remote;
mod rules;
mod held_key;
mod request_places;
mod selection;
pub mod sent;
mod sheet;
mod startup;
mod suggestion;
mod usage;
#[cfg(test)]
mod harness;

pub use attach::{
    Attached, Bytes, Clipboard, Draft, DraftKey, DropRefusal, DropStep, Dropped, LastPaste, Large, Marker, PASTED_IMAGE, Paste, PasteRoom,
    Pasted, SecondPaste,
    AttachedState, ReadGoes, RowPress, SendStep, Upload, attached_notice, drop_plan, drop_read, dropped_file, paste_plan, second_paste,
    paste_repeats, stays_attached_notice, ends_second_paste, UNDRAWABLE, UNREADABLE_ANSWER, loading_text, long_text_line, sending_text, size,
};
pub use attention::WorkingRow;
pub use code::{CodeSlot, DiffSlot, block_slots, diff_items, part_slots, touched_blocks};
#[cfg(test)]
pub use attention::{PROMPT_PLACEHOLDER, QUESTION_PLACEHOLDER, QUEUED_UNTIL_ANSWERED};
pub use sheet::{Direction, ZoneSheet, opened_line};
pub use children::{LinePress, ShowStep, Shown, Step, ToolLine, Which, trim_marker_words};
pub use background::{
    BackgroundChoice, DockLine, Finished, LinePart, STOP_TASK_PALETTE_TITLE, finished_key, WAITING_BADGE, conversation_tip, ellipsize, line_segments, line_stops, short_dir,
    stop_task_rows,
};
pub use asks::AskRow;
pub use held_key::HeldKey;
#[cfg(test)]
pub use request_places::HOLD;
pub use request_places::{Placed, RequestButton, RequestKey, RequestPlaces, Viewed};
pub use goal::{goal_actions, goal_line, goal_on};
pub use list::blocks::{
    ALLOWED_BY_BRINDLE, Block, BlockBody, CompactionTone, Inset, ShownPart, Splice, TailItem, ToolSheet, UserShown, line_summary,
    message_size_words, more_lines_words,
};
pub use list::steps::SummaryTone;
pub use failure::{ShownAction, ZoneNow, shown_actions};
pub use suggestion::shown_suggestion;
pub use list::change::Due;
#[cfg(test)]
pub(crate) use list::change::RENDER_PROBE;
pub use choosing::{Choose, LaunchChoice, Leaving, ListDone, ListFor, ListerState, OnChoosing, ZoneChoice};
pub use crate::server::agent::{LINK_DOWN, NotSent, ReplyError, StartFailure, too_old_text};
pub use ledger::{Replied, Sent, Tidy};
pub use points::{
    ActionsKey, FORK_FROM_HERE, FORK_PALETTE_TITLE, FORK_PLACE_TITLE, FORK_UNOPENED, MessageActions,
    REWIND_PALETTE_TITLE, REWIND_TO_HERE, confirm_line, rewind_text, user_part,
};
pub use login::{AfterLogin, CancelLogin, LoginChoice, LoginRow, LoginZoneEnd, MethodChoice, kept_login_choice};
pub use options::KeyOutcome;
pub use paging::{Earlier, Fetch};
pub use phase::{AgentPhase, Link, PromptStatus, SessionHandle};
pub use plan::{PlanParts, Plans, left_out, plan_status};
pub use prompt::{First, Submit};
pub use prompt_list::{on_enter, on_indent, on_outdent};
pub use startup::{PendingOption, Start, StepRow, StepState};
#[cfg(test)]
pub use phase::DisabledWhy;
#[cfg(test)]
pub use prompt::{ALREADY_QUEUED, UNSENT};
pub use question::{
    Back, CardAction, CardButtons, FieldDraft, FieldEdit, FirstStop, Forward, HeldFocus, KeyPlace, Next, Placement,
    QuestionCommand, QuestionDraft, QuestionPress, QuestionReply, QuestionStep, ReviewAnswer, SingleChoice, StepMark,
    StepTab, StepTabs, card_action, placement, question_key, shown_fields,
    Direction as StepDirection,
};
pub use queue::{QueueRow, Removal, Resend, SendNow, SendNowHow, Unqueue, attachment_count};
pub use recovery::{NoOffer, Offer, ProfileFound};
// Remote Control beside the options (`agents-remote-control`).
pub use remote::{RemoteAct, RemoteDoes, RemoteLook, RemoteView};
#[cfg(test)]
pub use remote::REMOTE_WHILE_WORKING;
// The permission rules beside them (`agents-permission-rules`).
pub use rules::{ALWAYS_ALLOW, AlwaysAllow, RulesAct, RulesLook, RulesView};
pub use selection::{ChatPoint, Place};
pub use limits::EpochSeconds;
// The settings dialog's Usage section reads a ledger's limits and figures
// as the zone does (OpenSpec change `agents-usage-ledger`, decision 8).
pub use limits::{LimitWindow, WindowStatus, claude_limits, codex_limits, time_left};
// And the agent's quota, every pool (OpenSpec change `agents-quota-status`).
pub use quota::{STALE_AFTER, SectionPool, section_pools};
// When a zone asks for Antigravity's limits (`agents-usage-antigravity`).
pub use quota::{QuotaAsk, quota_reader};
// The git row (`agents-git-status`).
pub use git::{DirFit, GitView, GitWatch, LineFit, LineWidths, RowTone, Trigger as GitTrigger, fit_line, git_dir, own_dir};
#[cfg(test)]
pub use limits::LimitSection;
#[cfg(test)]
pub use usage::WindowShown;
pub use usage::{ContextShown, Spend, UsageLevel, nano_label, spend_label, tokens as short_tokens};

/// A request's id on the session's connection (the client protocol's
/// `req`), which its `OK` or `ERROR` names.
pub type RequestId = u64;

/// What a change to the model asks of the view.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Absorbed {
    /// For the conversation's list, in order.
    pub splices: Vec<Splice>,
    /// The shown status, when it changed.
    pub status: Option<Option<State>>,
    pub notice: Option<AgentNotice>,
    pub title_changed: bool,
    pub queue_changed: bool,
    /// The launch's first prompt, when it is sent or left as a draft now.
    pub first: Option<First>,
    /// The launch's agent is choosing for the first time: what its launch
    /// asked for (OpenSpec change `agents-session-list`).
    pub choosing: Option<OnChoosing>,
    /// A prompt whose answer was lost with the link, settled now
    /// (OpenSpec change `agents-client-state-fixes`, decision 5).
    pub replied: Option<Replied>,
    /// The plan block changed (OpenSpec change `agents-plans`).
    pub plans_changed: bool,
    /// The conversation was cleared now (OpenSpec change
    /// `agents-clear-rename`): the tab drops its manual title.
    pub cleared: Option<crate::agent::shared::Cleared>,
    /// The zone went back to the main conversation from a subagent whose
    /// record or log went (OpenSpec change `agents-air-background-work`,
    /// decision 13): the entity ends the watch.
    pub unwatch: bool,
    /// The person's choices the agent now shows current, as the values a
    /// remembering profile keeps (OpenSpec change `agents-option-memory`,
    /// decision 2), in the order chosen.
    pub remembered: Vec<crate::agent_options::RememberedValue>,
    /// The conversation's values changed while its agent is ready, as its
    /// id and the values (OpenSpec change `agents-option-restore-fresh`,
    /// decision 6): the entity records them for the zone's host.
    pub conversation_values: Option<(String, Vec<brindle_remote_protocol::client::KeptOption>)>,
}

/// How much Markdown the zone rendered (OpenSpec change
/// `agents-absorb-cost`, decision 4): each render of an agent message, a
/// thought or a tool's text item, and the bytes each was given.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RenderStats {
    pub renders: u64,
    pub bytes: u64,
}

impl RenderStats {
    /// One render of `source`.
    fn rendered(&mut self, source: &str) {
        self.renders += 1;
        self.bytes += source.len() as u64;
    }

    /// One render of `entry`, when it is Markdown.
    fn rendered_entry(&mut self, entry: &Entry) {
        match entry {
            Entry::Agent { text, .. } | Entry::Thought { text } => self.rendered(text),
            Entry::User { .. }
            | Entry::Relayed { .. }
            | Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => {}
        }
    }
}

/// What a change compares against.
struct Before {
    status: Option<State>,
    title: String,
    queue: QueueRow,
}

/// An agent zone's model.
#[derive(Debug, Clone)]
pub struct ChatModel {
    /// The profile's name, the title until the agent names the
    /// conversation.
    profile: String,
    /// The session's facts the concerns read, which only the model writes
    /// (OpenSpec change `agents-model-state-ownership`, decision 1).
    session: Session,
    queue: QueueRow,
    /// The conversation's list, which alone writes the entries and what
    /// is kept for them (decision 3).
    list: ChatList,
    /// A prompt held or handed while the agent starts
    /// (`agents-fast-start`, decision 6).
    early: Early,
    /// An enter remembered while a prompt waits for its answer (OpenSpec
    /// change `agents-enter-while-sending`).
    behind: Option<Behind>,
    /// A spawned zone's start, for its steps and its log line
    /// (`agents-fast-start`, decisions 8 and 11).
    start: Option<Start>,
    /// The profile's starting options, shown pending until the agent's own
    /// options arrive (decision 9).
    starting_options: Vec<PendingOption>,
    /// The requests on their way and a prompt whose answer was lost with
    /// the link (decision 2).
    ledger: Ledger,
    refusal: Option<String>,
    /// The user typed after a `done` or `error` arrived.
    seen: bool,
    /// A restore's note, shown above the conversation.
    note: Option<String>,
    /// The endpoint's note, shown below a restore's: the agent got the SSH
    /// session's environment because the login shell's wasn't read.
    endpoint_note: Option<String>,
    /// The agent profile's command, the note beside the login row and a
    /// terminal login running beside the zone (decision 2).
    login: Login,
    /// Where the session was started, as its host spells it, for the dump.
    directory: Option<String>,
    /// The transcript's window and the entries before it.
    pages: Pages,
    /// Which notices are drawn (`[agent] transcript`), and the zone's own
    /// choice about the ones that setting hides (OpenSpec change
    /// `agents-transcript-verbosity`).
    transcript: crate::config::Transcript,
    details: Details,
    /// What the zone knows of choosing (OpenSpec change
    /// `agents-session-list`).
    choosing: Choosing,
    /// The agent's slash commands and the session's options, as the
    /// transcript last had them (OpenSpec change `agents-commands`).
    commands: Vec<SlashCommand>,
    options: Vec<SessionOption>,
    /// Whether Remote Control is on, as the transcript last had it, and
    /// whether the session's core takes `AGENT_REMOTE` (its `WELCOME`'s
    /// `remote`; OpenSpec change `agents-remote-control`).
    remote: Option<crate::agent::transcript::RemoteControl>,
    takes_remote: bool,
    /// The permission rules' state, as the transcript last had it; and whether
    /// the session's core takes rules (`None` until it runs), and whether the
    /// config has any for the session (OpenSpec change
    /// `agents-permission-rules`, decision 10).
    rules: Option<crate::agent::transcript::RulesState>,
    takes_rules: (Option<bool>, bool),
    /// The agent's plans and whether they show open (OpenSpec change
    /// `agents-plans`).
    plans: Plans,
    /// The prompt input's text and cursor as last typed, which the
    /// completion list follows.
    draft: (String, usize),
    /// The ids of the inline tokens in `draft`'s text, in order
    /// (`agents-prompt-paste-attachment`): the n-th of its token characters
    /// is the n-th.
    draft_tokens: Vec<u64>,
    /// The completion list while it shows.
    completion: Option<Completion>,
    /// Escape closed the list: it stays closed until the text stops being
    /// a command word.
    dismissed: bool,
    /// The `@` word's file searches and their answer (OpenSpec change
    /// `agents-file-mentions`).
    mentions: mention::Mentions,
    /// The next prompt's attachments and the send in progress (decision 2).
    outbox: attach::Outbox,
    /// The zone's one sheet (OpenSpec change `agents-ui-reference-gaps`):
    /// an attachment's open row is its `Attachment`.
    sheet: ZoneSheet,
    /// Whether the session's core takes `AGENT_CLEAR` (its `WELCOME`'s
    /// `clear`), and how far a clear sent from here has got (OpenSpec
    /// change `agents-clear-rename`).
    clears: bool,
    clear: options::ClearProgress,
    /// Whether the session's core takes `AGENT_SEND_NOW` (its `WELCOME`'s
    /// `send_now`; OpenSpec change `agents-prompt-ghost-text-send-now`).
    send_now_offered: bool,
    /// Whether the session's core takes `AGENT_REWIND`, `AGENT_FORK`,
    /// `AGENT_ARCHIVE` and `AGENT_RENAME` (its `WELCOME`'s `manage`;
    /// OpenSpec change `agents-air-session-management`): a user message
    /// offers Rewind and Fork only then.
    manages: bool,
    /// The agent's predicted next prompt, as the transcript last had it,
    /// and whether `[agent] prompt_suggestions` lets it show (OpenSpec
    /// change `agents-air-extensions`, decision 8).
    suggestion: Option<String>,
    suggestions: crate::config::Suggestions,
    /// The waiting questions' drafts, previews and refusals (OpenSpec
    /// change `agents-form-elicitation`; decision 2).
    questions: question::Questions,
    /// The session's subagents, background tasks and goal, the shown
    /// conversation and the shown subagent's list (OpenSpec change
    /// `agents-air-background-work`, decision 13).
    threads: children::Threads,
    /// The person's option choices waiting for the agent to show them
    /// current (OpenSpec change `agents-option-memory`, decision 2).
    chosen: options::Chosen,
    /// The values the conversation last had while its agent was ready
    /// (OpenSpec change `agents-option-restore-fresh`, decision 6).
    conversation_values: options::ConversationValues,
    /// The zone's directory's git state, and when it asks for it (OpenSpec
    /// change `agents-git-status`, decision 5).
    git: GitWatch,
    /// What the zone does of the files its agent sent: showing them in
    /// their folders, downloads, thumbnails, and the open image (OpenSpec
    /// changes `agents-mcp-server`, decision 14, and `agents-sent-files`).
    sent: sent::SentModel,
}

/// How the agent's own turn ended (OpenSpec change
/// `agents-form-elicitation`, decision 14): on its own, which shows `done`
/// as a prompt's turn ending normally does, or after the person stopped
/// it, which shows `idle` as a cancelled turn does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AgentTurnEnd {
    Done,
    Stopped,
}

fn running(turn: &TurnState) -> bool {
    match turn {
        TurnState::Working | TurnState::Blocked | TurnState::Cancelling => true,
        TurnState::Idle | TurnState::Ended { .. } | TurnState::Failed { .. } => false,
    }
}

impl ChatModel {
    /// Whether a turn runs: Brindle's prompt's, or the agent's own
    /// (OpenSpec change `agents-form-elicitation`, decision 14).
    pub(super) fn turn_running(&self) -> bool {
        self.session.turn_running()
    }

    /// A zone of `profile`'s agent, with a launch's `first` prompt (only a
    /// launch has one: a restored or attached zone never does).
    pub fn new(profile: impl Into<String>, first: Option<FirstPrompt>) -> Self {
        let profile = profile.into();
        Self {
            list: ChatList::of(&profile),
            profile,
            session: Session::new(),
            queue: QueueRow::None,
            early: first.map_or(Early::None, Early::Launch),
            behind: None,
            start: None,
            starting_options: Vec::new(),
            ledger: Ledger::default(),
            refusal: None,
            seen: false,
            note: None,
            endpoint_note: None,
            login: Login::default(),
            directory: None,
            pages: Pages::default(),
            transcript: crate::config::Transcript::Normal,
            details: Details::AsSetting,
            choosing: Choosing::default(),
            commands: Vec::new(),
            options: Vec::new(),
            remote: None,
            takes_remote: false,
            rules: None,
            takes_rules: (None, false),
            plans: Plans::default(),
            draft: (String::new(), 0),
            draft_tokens: Vec::new(),
            completion: None,
            dismissed: false,
            mentions: mention::Mentions::default(),
            outbox: attach::Outbox::default(),
            sheet: ZoneSheet::Closed,
            suggestion: None,
            suggestions: crate::config::Suggestions::On,
            clears: false,
            clear: options::ClearProgress::None,
            send_now_offered: false,
            manages: false,
            questions: question::Questions::default(),
            threads: children::Threads::default(),
            chosen: options::Chosen::default(),
            conversation_values: options::ConversationValues::default(),
            git: GitWatch::default(),
            sent: sent::SentModel::default(),
        }
    }

    /// The zone's directory's git state, and when it asks for it (OpenSpec
    /// change `agents-git-status`).
    pub fn git(&self) -> &GitWatch {
        &self.git
    }

    pub fn git_mut(&mut self) -> &mut GitWatch {
        &mut self.git
    }

    /// The predicted next prompt its button shows now
    /// ([`shown_suggestion`]), whole.
    pub fn suggestion(&self) -> Option<&str> {
        shown_suggestion(
            self.session.turn(),
            self.session.phase(),
            &self.queue,
            self.suggestions,
            self.shown_which(),
            self.suggestion.as_deref(),
        )
    }

    /// `[agent] prompt_suggestions` from a config load: `true` when it
    /// changed, so the zone draws again (a reload hides or shows the
    /// button at once).
    pub fn set_suggestions(&mut self, suggestions: crate::config::Suggestions) -> bool {
        let changed = self.suggestions != suggestions;
        self.suggestions = suggestions;
        changed
    }

    /// The setting, for the dump's `--- agent` line.
    pub(super) fn suggestions_setting(&self) -> crate::config::Suggestions {
        self.suggestions
    }

    /// What the failure alerts' actions read of the zone now.
    pub(super) fn zone_now(&self) -> ZoneNow {
        self.list_context().zone()
    }

    /// The buttons failure entry `entry`'s alert shows now
    /// ([`shown_actions`]).
    pub fn failure_actions(&self, entry: EntryId) -> Vec<ShownAction> {
        shown_actions(entry, self.list.entries(), self.zone_now())
    }

    /// The failure alerts' buttons the zone's keyboard path holds now, in
    /// the conversation's order: only the newest failure offers any.
    pub fn failure_stops(&self) -> Vec<(EntryId, ShownAction)> {
        let Some(&newest) = self.list.facts().failures.last() else { return Vec::new() };
        self.failure_actions(newest).into_iter().map(|action| (newest, action)).collect()
    }

    /// The agent profile's command, as the session was started with it.
    pub fn set_command(&mut self, command: AgentCommand) {
        self.login.set_command(command);
    }

    /// Where the session was started (OpenSpec change
    /// `agents-directory-picker` decision 16): the full path the dump shows.
    pub fn set_directory(&mut self, directory: Option<String>) {
        self.directory = directory;
    }

    /// A restore's note (a recorded profile gone from the config).
    pub fn set_note(&mut self, note: impl Into<String>) {
        self.note = Some(note.into());
    }

    /// Adds `line` to the note, after what it says already (a start can say
    /// more than one thing: the variables it goes without, and that its
    /// base environment fell back); a line it holds already isn't added
    /// twice.
    pub fn add_note(&mut self, line: &str) {
        self.note = match self.note.take() {
            Some(held) if held.split("; ").any(|part| part == line) => Some(held),
            Some(held) => Some(format!("{held}; {line}")),
            None => Some(line.to_string()),
        };
    }

    /// Drops the note when it is `note` (a start's waiting line, once its
    /// secrets came), and leaves any other.
    pub fn clear_note(&mut self, note: &str) {
        if self.note.as_deref() == Some(note) {
            self.note = None;
        }
    }

    /// The profile was renamed.
    pub fn set_profile_name(&mut self, profile: impl Into<String>) {
        self.profile = profile.into();
        self.list.set_profile(&self.profile);
    }

    /// The zone's profile's name.
    pub fn profile_name(&self) -> &str {
        &self.profile
    }

    pub fn phase(&self) -> &AgentPhase {
        self.session.phase()
    }

    /// The link: the entity's replay end goes through
    /// [`replay_ended`](Self::replay_ended); the git ask reads it, asking
    /// nothing while it is down (`agents-git-status`).
    pub fn link(&self) -> Link {
        self.session.link()
    }

    #[cfg(test)]
    pub fn life(&self) -> SessionLife {
        self.session.life()
    }

    /// The conversation's turn: a zone asking for its agent's limits at a
    /// turn's end reads it (`agents-usage-antigravity`).
    pub fn turn(&self) -> &TurnState {
        self.session.turn()
    }

    pub fn queue(&self) -> &QueueRow {
        &self.queue
    }

    /// A restore's note alone; the view shows [`ChatModel::notes`].
    #[cfg(test)]
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// The agent's start fell back to the endpoint's SSH environment, as
    /// `text` says. The latest start's word replaces an earlier one's.
    pub fn set_endpoint_note(&mut self, text: impl Into<String>) {
        self.endpoint_note = Some(text.into());
    }

    /// The notes shown above the conversation, one line each: a restore's,
    /// then the endpoint's.
    pub fn notes(&self) -> impl Iterator<Item = &str> {
        self.note.as_deref().into_iter().chain(self.endpoint_note.as_deref())
    }

    /// The refusal shown beside the prompt input.
    pub fn refusal(&self) -> Option<&str> {
        self.refusal.as_deref()
    }

    /// The zone's title (OpenSpec change `agents-session-title`, decision
    /// 5): the title the agent gave the conversation the zone last knew,
    /// else the profile's name. The agent's own name never titles it.
    pub fn title(&self) -> String {
        self.session
            .conversation()
            .and_then(|conversation| conversation.title.clone())
            .unwrap_or_else(|| self.profile.clone())
    }

    /// Whether a tab renamed to `title` asks the agent to rename its
    /// conversation (OpenSpec change `agents-session-info`, decision 8):
    /// only while the agent is ready, when its conversation takes a title,
    /// and when `title` isn't the conversation's already.
    pub fn retitle(&self, title: &str) -> bool {
        let ready = match self.session.phase() {
            AgentPhase::Live(AgentState::Ready { .. }) => true,
            AgentPhase::Live(
                AgentState::Starting { .. }
                | AgentState::Choosing { .. }
                | AgentState::LoginRequired { .. }
                | AgentState::LoggingIn { .. }
                | AgentState::Failed { .. }
                | AgentState::Exited { .. }
                | AgentState::Lost { .. },
            )
            | AgentPhase::Connecting
            | AgentPhase::NotStarted(_)
            | AgentPhase::Lost { .. }
            | AgentPhase::Broken { .. } => false,
        };
        let Some(conversation) = self.session.conversation().filter(|_| ready) else { return false };
        conversation.retitle && !title.trim().is_empty() && conversation.title.as_deref() != Some(title)
    }

    /// The agent's name for the failure texts' `{agent}`: its name from the
    /// last `Ready` that gave one (kept after it exits or fails), else the
    /// profile's.
    pub fn agent_label(&self) -> String {
        self.session.agent_name().map_or_else(|| self.profile.clone(), str::to_string)
    }

    fn before(&self) -> Before {
        Before { status: self.shown_status(), title: self.title(), queue: self.queue.clone() }
    }

    /// The session's thread handed over the running session
    /// (`AgentEvent::SessionRunning`, decision 2): requests can go, and a
    /// first prompt or a launch's list waiting for it goes now.
    pub fn session_running(&mut self) -> Absorbed {
        // A search sent before is an earlier session's, whose answer may
        // never come (OpenSpec change `agents-file-mentions`).
        self.mentions.new_session();
        self.sent_online();
        self.life_event(|model| model.session.set_handle(SessionHandle::Running))
    }

    /// The link to the endpoint went down or came back. An enter remembered
    /// before it went doesn't outlive it.
    pub fn set_link(&mut self, link: Link) -> Absorbed {
        self.sent_online();
        match link {
            Link::Reconnecting => drop(self.forget_enter()),
            Link::Up => {}
        }
        self.life_event(|model| model.session.set_link(link))
    }

    /// A replay ended: it ends a reconnect, bringing the link back up; a
    /// replay on a link already up (an attach's) changes nothing.
    pub fn replay_ended(&mut self) -> Option<Absorbed> {
        match self.session.link() {
            Link::Reconnecting => Some(self.set_link(Link::Up)),
            Link::Up => None,
        }
    }

    /// A change from outside the transcript: what an update marked is
    /// drawn first, so its splices come before the change's.
    fn life_event(&mut self, change: impl FnOnce(&mut Self)) -> Absorbed {
        let before = self.before();
        let mut splices = self.draw(Due::All);
        change(self);
        let (list, context) = self.list_in_context();
        splices.extend(list.after_life_event(Rows::All, &context));
        self.finish(before, splices, StatusFrom::Unchanged)
    }

    /// What every change ends with, `status_from` saying where the newest
    /// turn or agent-state event of the change was folded (decision 8): one
    /// from a replay raises nothing, sends no first prompt and starts no
    /// launch's choice.
    fn finish(&mut self, before: Before, splices: Vec<Splice>, status_from: StatusFrom) -> Absorbed {
        let replayed = status_from == StatusFrom::Replay;
        let running = self.session.handle() == SessionHandle::Running;
        self.drop_enter_if_disabled();
        // Before the queue row, which shows a launch's prompt only while it
        // is held.
        let first = self.settle_early(status_from);
        // The agent's own options take the profile's place.
        if !self.options.is_empty() {
            self.starting_options.clear();
        }
        self.queue = self.queue_now();
        // The note beside the login row goes with it; a terminal login
        // whose agent moved on (it exited, the session ended) is forgotten.
        if !self.needs_login() {
            self.login.forget();
        }
        let status = self.shown_status();
        let changed = status != before.status;
        // The working row's splice comes with the draw (`ChatModel::working`,
        // OpenSpec change `agents-absorb-cost` decision 4).
        // A conversation started: the session is an ordinary one now; a
        // launch's list waits for the session too (decision 2).
        let choosing = self.choosing.take_launch(&self.session, replayed, running);
        let remembered = self.settle_chosen();
        let conversation_values =
            self.conversation_values.settle(self.session.phase(), self.session.conversation(), &self.options);
        Absorbed {
            choosing,
            splices,
            status: changed.then_some(status),
            notice: if changed { self.notice(before.status, status, replayed) } else { None },
            title_changed: self.title() != before.title,
            queue_changed: self.queue != before.queue,
            first,
            replied: None,
            plans_changed: false,
            cleared: None,
            unwatch: false,
            remembered,
            conversation_values,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::harness::*;
    use super::*;

    /// `agents-session-info` decision 8: a rename is sent only to a ready
    /// agent whose conversation takes a title, and only for a title that
    /// isn't its already.
    #[test]
    fn a_rename_goes_to_a_ready_agent_that_takes_a_title() {
        let mut zone = Zone::new(None);
        assert!(!zone.model.retitle("Build"), "no agent yet");
        zone.feed(&[session_info(Some("Old"), None, true)]);
        assert!(!zone.model.retitle("Build"), "starting");
        zone.feed(&[ready()]);
        assert!(zone.model.retitle("Build"));
        assert!(!zone.model.retitle("Old"), "the conversation's title already");
        assert!(!zone.model.retitle("  "), "a blank title");
        zone.feed(&[session_info(Some("Old"), None, false)]);
        assert!(!zone.model.retitle("Build"), "an agent that doesn't take a title");
        zone.feed(&[session_info(None, None, true)]);
        assert!(zone.model.retitle("Build"), "an untitled conversation");
        for state in [
            AgentState::starting(),
            AgentState::LoginRequired { message: "log in".into(), methods: Vec::new() },
            AgentState::Exited { code: Some(0), stderr: String::new() },
            AgentState::Lost { message: "gone".into() },
        ] {
            zone.feed(&[agent_state(state.clone())]);
            assert!(!zone.model.retitle("Build"), "{state:?}");
        }
        assert!(!Zone::ready().model.retitle("Build"), "a ready agent with no conversation");
    }

    /// A rename's answer: an OK changes nothing until the conversation
    /// does; the server's refusal is the notice line's text; one that
    /// couldn't go says nothing, the tab reading the new name already.
    #[test]
    fn a_renames_answer() {
        let mut zone = Zone::ready();
        zone.model.sent(3, Sent::SetTitle);
        assert_eq!(zone.model.replied(3, Ok(())), Replied::Nothing);
        zone.model.sent(4, Sent::SetTitle);
        assert_eq!(
            zone.model.replied(4, Err("session 2: the agent can't take a title".into())),
            Replied::TitleRefused("the conversation wasn't renamed: the agent can't take a title".into())
        );
        assert_eq!(zone.model.refusal(), None, "not beside the input");
        for why in [NotSent::Gone, NotSent::LinkDown, NotSent::Starting] {
            assert_eq!(zone.model.not_sent(Sent::SetTitle, why), Replied::Nothing, "{why:?}");
            assert_eq!(zone.model.refusal(), None, "{why:?}");
        }
    }

    /// `agents-plans` 6.2a: a dismissal's OK changes nothing (the plan goes
    /// with the server's removal); a refusal, or one that couldn't go once
    /// the session is gone or the link is down, is the notice line's text,
    /// never beside the input; one held while the session starts says
    /// nothing.
    #[test]
    fn a_dismissals_answer() {
        let mut zone = Zone::ready();
        zone.model.sent(3, Sent::DismissPlan);
        assert_eq!(zone.model.replied(3, Ok(())), Replied::Nothing);
        zone.model.sent(4, Sent::DismissPlan);
        assert_eq!(
            zone.model.replied(4, Err("session 2: the session has no plan \"design\"".into())),
            Replied::PlanRefused("the plan wasn't dismissed: the session has no plan \"design\"".into())
        );
        assert_eq!(zone.model.refusal(), None, "not beside the input");
        for (why, text) in [(NotSent::Gone, UNSENT), (NotSent::LinkDown, LINK_DOWN)] {
            let refused = Replied::PlanRefused(format!("the plan wasn't dismissed: {text}"));
            assert_eq!(zone.model.not_sent(Sent::DismissPlan, why), refused, "{why:?}");
            assert_eq!(zone.model.refusal(), None, "{why:?}");
        }
        assert_eq!(zone.model.not_sent(Sent::DismissPlan, NotSent::Starting), Replied::Nothing);
    }

    /// `agents-session-info` decision 5, as the Context shows it
    /// (`agents-ui-ai-elements` decision 9): it follows the conversation
    /// the zone last saw, through an exit.
    #[test]
    fn the_context_follows_the_conversation() {
        let now = EpochSeconds(1_800_000_000);
        let mut zone = Zone::ready();
        assert_eq!(zone.model.context(now), None);
        zone.feed(&[session_info(None, None, false)]);
        assert_eq!(zone.model.context(now), None, "no usage yet");
        zone.feed(&[session_info(None, Some((29_754, 400_000)), false)]);
        let shown = zone.model.context(now).unwrap();
        assert_eq!((shown.trigger.as_str(), shown.level), ("7% context", UsageLevel::Normal));
        zone.feed(&[agent_state(AgentState::Exited { code: Some(0), stderr: String::new() })]);
        let percent = zone.model.context(now).and_then(|shown| shown.window).and_then(|window| window.percent);
        assert_eq!(percent, Some(7), "kept once the agent exits");
    }

    /// OpenSpec change `agents-usage-claude` task 2.4: the limits follow
    /// the conversation's latest `_claude/rateLimit`, through an exit.
    #[test]
    fn the_limits_note_follows_the_conversation() {
        let now = EpochSeconds(1_800_000_000);
        let label = |zone: &Zone| zone.model.limits_note(now).and_then(|view| view.shown).map(|shown| shown.label);
        let mut zone = Zone::ready();
        assert_eq!(zone.model.limits_note(now), None);
        zone.feed(&[session_info(None, Some((29_754, 400_000)), false)]);
        assert_eq!(zone.model.limits_note(now), None, "no limits yet");
        let limits = |five: f64, week: f64| {
            format!(
                r#"{{"unifiedWindows":{{"five_hour":{{"utilization":{five},"resetsAt":{},"status":"allowed"}},"seven_day":{{"utilization":{week},"resetsAt":{},"status":"allowed"}}}}}}"#,
                now.0 + 40 * 60,
                now.0 + 2 * 86_400 + 5 * 3_600
            )
        };
        zone.feed(&[rate_limited(&limits(0.17, 0.81))]);
        assert_eq!(label(&zone).as_deref(), Some("Week 81% · resets 2d"));
        zone.feed(&[rate_limited(&limits(0.92, 0.85))]);
        assert_eq!(label(&zone).as_deref(), Some("5h 92% · resets 40m"), "the second update");
        zone.feed(&[agent_state(AgentState::Exited { code: Some(0), stderr: String::new() })]);
        assert_eq!(label(&zone).as_deref(), Some("5h 92% · resets 40m"), "kept once the agent exits");
    }

    /// `agents-session-title` decision 5: the title is the conversation's
    /// title, else the profile's name; the agent's own name labels only
    /// the failure texts.
    #[test]
    fn the_title_is_the_conversations_else_the_profiles() {
        use crate::agent::transcript::Continuation;
        let mut zone = Zone::new(None);
        assert_eq!(zone.model.title(), "Fake");
        assert!(!zone.feed(&[conversation_event(Continuation::Resume), ready()]).title_changed);
        assert_eq!(zone.model.title(), "Fake", "the agent's own name doesn't title the zone");
        assert_eq!(zone.model.agent_label(), "Fake Agent");
        let absorbed = zone.feed(&[titled(Some("Hello.txt file creation"))]);
        assert!(absorbed.title_changed);
        assert_eq!(zone.model.title(), "Hello.txt file creation");
        assert!(!zone.feed(&[titled(Some("Hello.txt file creation"))]).title_changed, "the same title");
        // An exit keeps the conversation, and with it the title.
        zone.feed(&[agent_state(AgentState::Exited { code: Some(0), stderr: String::new() })]);
        assert_eq!(zone.model.title(), "Hello.txt file creation");
        assert_eq!(zone.model.agent_label(), "Fake Agent");
        let absorbed = zone.feed(&[titled(None)]);
        assert!(absorbed.title_changed);
        assert_eq!(zone.model.title(), "Fake", "a cleared title brings the profile's name back");

        // A profile rename retitles an untitled zone, and not a titled one.
        let mut renamed = Zone::ready();
        renamed.model.set_profile_name("Renamed");
        assert_eq!(renamed.model.title(), "Renamed");
        assert_eq!(renamed.model.agent_label(), "Fake Agent");
        renamed.feed(&[titled(Some("Named"))]);
        renamed.model.set_profile_name("Again");
        assert_eq!(renamed.model.title(), "Named");
        let unnamed = Zone::new(None);
        assert_eq!(unnamed.model.agent_label(), "Fake", "no Ready yet: the profile's");
    }

    /// Decision 5: a respawn into a new server session shows the old
    /// conversation's title until the new session's (untitled)
    /// conversation arrives, then the profile's name.
    #[test]
    fn a_respawn_falls_back_to_the_profiles_name_once_its_conversation_arrives() {
        use crate::agent::transcript::Continuation;
        let mut zone = Zone::new(None);
        zone.feed(&[conversation_event(Continuation::Resume), ready()]);
        zone.feed(&[titled(Some("Old"))]);
        zone.feed(&[agent_state(AgentState::Exited { code: Some(1), stderr: String::new() })]);
        // The new session's log, replayed from the start: no conversation yet.
        let absorbed = zone.replay(&[agent_state(AgentState::starting())]);
        assert!(!absorbed.title_changed);
        assert_eq!(zone.model.title(), "Old", "kept while the new log has no conversation");
        let absorbed = zone.feed(&[conversation_event(Continuation::Resume), ready()]);
        assert!(absorbed.title_changed);
        assert_eq!(zone.model.title(), "Fake");
    }

    /// OpenSpec change `agents-absorb-cost` decision 5's guard: the frames
    /// one drained update takes render a growing message once, however
    /// many of them appended to it.
    #[test]
    fn a_batch_of_appends_absorbed_in_one_update_renders_the_message_once() {
        use crate::agent::transcript::Event;
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("hi")), added(2, agent("Hel"))]);
        let before = zone.model.render_stats().renders;
        let append = |text: &str| [Event::Appended { id: EntryId(2), text: text.into() }];
        zone.feed_batch(&[&append("lo"), &append(" the"), &append("re")]);
        assert_eq!(zone.model.render_stats().renders - before, 1);
        assert_eq!(zone.model.message_text(EntryId(2)), Some("Hello there"));
    }

    /// Decision 8's table on a fixed conversation: a tool's text item is
    /// held once beside its entry and once rendered, its line one block.
    #[test]
    fn held_text_counts_the_copies() {
        use crate::agent::tool::RowState;
        use crate::agent::transcript::ToolItem;
        let mut zone = Zone::ready();
        let tool = in_progress("c1", vec![ToolItem::Text { text: "abcdefgh".repeat(512), cut: false }]);
        zone.feed(&[
            added(1, user(&"u".repeat(2048))),
            turn(TurnState::Working),
            added(2, agent(&"a".repeat(10 * 1024))),
            added(3, tool),
        ]);
        assert_eq!(row(&zone.model, 3), (RowState::Closed, 1));
        let held = zone.model.list.held_text();
        assert_eq!(held.entries, 2048 + 10 * 1024 + 4096, "{held:?}");
        // The tool text is held once beside its entry, and once rendered:
        // the renders' cache and the drawn part keep no source (their types
        // hold none since 4.3 and 5.7).
        assert_eq!((held.user_parts, held.rendered, held.text_renders), (2048, 10 * 1024, 4096), "{held:?}");
    }

    /// The end of a replay brings a reconnecting link back up, and does
    /// nothing on a link that is up.
    #[test]
    fn a_replay_ends_a_reconnect_and_nothing_else() {
        let mut zone = Zone::ready();
        assert_eq!(zone.model.replay_ended(), None, "an attach's replay");
        assert_eq!(zone.model.link(), Link::Up);
        zone.model.set_link(Link::Reconnecting);
        assert!(zone.model.replay_ended().is_some(), "a reconnect's replay");
        assert_eq!(zone.model.link(), Link::Up);
        assert_eq!(zone.model.replay_ended(), None);
    }
}
