//! What asks for the user's attention: the shown status and the seen
//! rule, the working row, permissions, questions, the agent's own turn,
//! notices and the banner.

use std::collections::BTreeSet;

use gpui::SharedString;

use crate::agent::close::AgentBusy;
use crate::agent::asked::{self, Call, Heading, ONE_LINE, Pending, Says};
use crate::agent::transcript::{
    Activity, AgentState, AgentTurn, BackgroundTask, Entry, EntryId, TaskKind, TaskState, ThreadId, ToolKind, TurnState, status_of,
};
use brindle_term_core::status::State;

use super::asks::AskRow;
use super::{AgentTurnEnd, ChatList, ChatModel, running};
use super::blocks::{BlockBody, PermissionButton, buttons};
use super::phase::{AgentPhase, Link, Session, SessionLife};
use super::queue::stop_word;

/// The prompt input's placeholder.
pub const PROMPT_PLACEHOLDER: &str = "Message the agent";

/// The prompt input's placeholder while a question waits during a turn
/// (OpenSpec change `agents-form-elicitation`, decision 10).
pub const QUESTION_PLACEHOLDER: &str = "Answer the question above first; a message now waits until then";

/// What the queue row says a waiting prompt waits for while a question
/// waits during a turn (decision 10): `queued · until the question is
/// answered`.
pub const QUEUED_UNTIL_ANSWERED: &str = "until the question is answered";

/// What the working row at the end of the conversation says while a turn
/// runs (decision 2): it isn't an entry and is never copied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkingRow {
    /// `Working…`. A running tool call shimmers on its own line instead
    /// of naming itself here (OpenSpec change `agents-ui-reference-gaps`,
    /// decision 4).
    Working,
    /// `Stopping…`: a cancel is on its way, or a stop of the agent's own
    /// turn.
    Stopping,
    /// `<profile name> is working`: the agent runs a turn of its own, with
    /// no prompt of Brindle's out (OpenSpec change
    /// `agents-form-elicitation`, decision 14).
    Agent { profile: SharedString },
    /// The name of the agent's own turn's task (`Claude is working`), while
    /// a task of kind `turn` runs and the agent's own turn does (OpenSpec
    /// change `agents-air-background-work`, decision 7).
    Task { name: SharedString },
}

impl WorkingRow {
    /// The row's words.
    pub fn text(&self) -> SharedString {
        match self {
            Self::Working => "Working…".into(),
            Self::Stopping => "Stopping…".into(),
            Self::Agent { profile } => format!("{profile} is working").into(),
            Self::Task { name } => name.clone(),
        }
    }

    /// Whether the row is the agent's own turn's, not one Brindle sent.
    pub fn agents_own(&self) -> bool {
        match self {
            Self::Agent { .. } | Self::Task { .. } => true,
            Self::Working | Self::Stopping => false,
        }
    }
}

/// The word a permission notification puts before the request's title for
/// its tool call's kind (decision 6); none for `other`.
pub fn kind_word(kind: ToolKind) -> Option<&'static str> {
    match kind {
        ToolKind::Read => Some("Read"),
        ToolKind::Edit => Some("Edit"),
        ToolKind::Delete => Some("Delete"),
        ToolKind::Move => Some("Move"),
        ToolKind::Search => Some("Search"),
        ToolKind::Execute => Some("Command"),
        ToolKind::Think => Some("Think"),
        ToolKind::Fetch => Some("Fetch"),
        ToolKind::SwitchMode => Some("Mode"),
        ToolKind::Other => None,
    }
}

/// What a blocked zone waits on, newest first: a permission request or a
/// question (OpenSpec change `agents-form-elicitation`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asking {
    Permission,
    Question,
}

/// An agent notification's title (decision 6): the profile's name, then
/// ` needs permission` for a request or ` needs an answer` for a question
/// (`state` blocked, `asking` saying which), then ` — <zone title>` when
/// the zone's title isn't the profile's name.
pub fn notice_title(profile: &str, zone_title: &str, state: State, asking: Asking) -> String {
    let mut title = profile.to_string();
    match (state, asking) {
        (State::Blocked, Asking::Permission) => title.push_str(" needs permission"),
        (State::Blocked, Asking::Question) => title.push_str(" needs an answer"),
        (State::Done | State::Error | State::Idle | State::Working, _) => {}
    }
    if !zone_title.trim().is_empty() && zone_title.trim() != profile.trim() {
        title.push_str(" — ");
        title.push_str(zone_title);
    }
    title
}

/// What a permission notification says is asked (OpenSpec changes
/// `agents-permission-command` and `agents-permission-row-order`): the
/// request's `title`, then the command it doesn't hold, each on one line of
/// at most [`ONE_LINE`] characters ([`asked::on_one_line`]), so neither can
/// make the line of options below; then the directory that isn't the
/// session's.
fn asked_line(title: &str, says: &Says, directory: Option<&str>, parameters: bool) -> String {
    let mut line = asked::on_one_line(title, ONE_LINE);
    match says {
        Says::Command { text, cut } => {
            line.push_str(" — ");
            let text = asked::on_one_line(text, ONE_LINE);
            line.push_str(&text);
            if *cut && !text.ends_with('…') {
                line.push('…');
            }
        }
        Says::Unread => line.push_str(" (Brindle can't tell which command)"),
        Says::Garbled => line.push_str(" (Brindle can't read what it asks)"),
        Says::Shown | Says::NoCommand | Says::NoDetails | Says::Incomplete => {}
    }
    if let Some(directory) = directory {
        line.push_str(&format!(" (in {})", asked::on_one_line(directory, ONE_LINE)));
    }
    if parameters {
        line.push_str(" (with other parameters)");
    }
    line
}

/// A permission notification's body (decision 6): the request's title,
/// after its tool call's kind word and a colon when `kind` has one; then,
/// on a second line, the options' names in the row's order joined by
/// ` · `, ending ` · +N more` for the `more` other requests waiting.
pub fn permission_body(title: &str, kind: Option<ToolKind>, options: &[PermissionButton], more: usize) -> String {
    let first = match kind.and_then(kind_word) {
        Some(word) => format!("{word}: {title}"),
        None => title.to_string(),
    };
    let mut second: Vec<String> = options.iter().map(|o| asked::on_one_line(&o.name, ONE_LINE)).collect();
    if more > 0 {
        second.push(format!("+{more} more"));
    }
    if second.is_empty() { first } else { format!("{first}\n{}", second.join(" · ")) }
}

/// A subagent's request's notification body: [`permission_body`] of its
/// title, which names the subagent, and what it asks ([`asked_line`]), with
/// its call's kind and its options.
fn ask_body(row: &AskRow, more: usize) -> String {
    match &row.block.body {
        BlockBody::Permission { title, options, call, says, directory, parameters, .. } => {
            permission_body(&asked_line(title, says, directory.as_deref(), *parameters), call.map(|(kind, _)| kind), options, more)
        }
        BlockBody::UserText { .. }
        | BlockBody::AgentPart { .. }
        | BlockBody::Thought { .. }
        | BlockBody::Tool { .. }
        | BlockBody::Notice { .. }
        | BlockBody::Question { .. }
        | BlockBody::Failure { .. }
        | BlockBody::Compaction { .. }
        | BlockBody::Relayed { .. }
        | BlockBody::Commentary { .. }
        | BlockBody::Sent { .. }
        | BlockBody::Subagent { .. }
        | BlockBody::SubagentMessage { .. }
        | BlockBody::Steps { .. } => format!("{} asks permission", row.name),
    }
}

/// A question notification's body (OpenSpec change
/// `agents-form-elicitation`, decision 9): the question's message, cut to
/// its first line; then, on a second line, its fields' titles in the
/// form's order joined by ` · `, ending ` · +N more` for the `more` other
/// requests and questions waiting.
pub fn question_body(message: &str, fields: &[&str], more: usize) -> String {
    let first = message.lines().next().unwrap_or_default();
    let mut second: Vec<String> = fields.iter().map(|title| title.to_string()).collect();
    if more > 0 {
        second.push(format!("+{more} more"));
    }
    if second.is_empty() { first.to_string() } else { format!("{first}\n{}", second.join(" · ")) }
}

/// A desktop notification an agent zone raises (decision 10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentNotice {
    pub title: String,
    pub body: String,
}

impl ChatModel {
    /// The status the zone shows (decision 10): its activity's, while the
    /// phase is live; none outside it; a `done` or `error` the user has
    /// seen by typing is dropped until the activity changes.
    pub fn shown_status(&self) -> Option<State> {
        match self.session.phase() {
            AgentPhase::Live(_) => {}
            AgentPhase::Connecting | AgentPhase::NotStarted(_) | AgentPhase::Lost { .. } | AgentPhase::Broken { .. } => {
                return None;
            }
        }
        let state = status_of(self.activity());
        match state {
            State::Done | State::Error if self.seen => None,
            State::Done | State::Error | State::Idle | State::Working | State::Blocked => Some(state),
        }
    }

    /// The user typed into the prompt input: a `done` or `error` showing
    /// is seen. The new shown status, when it changed.
    pub fn seen(&mut self) -> Option<Option<State>> {
        let before = self.shown_status();
        match status_of(self.activity()) {
            State::Done | State::Error => self.seen = true,
            State::Idle | State::Working | State::Blocked => {}
        }
        let after = self.shown_status();
        (after != before).then_some(after)
    }

    /// The working row at the end of the conversation (decision 2): none
    /// unless the agent is ready on an open session; `Working…` while the
    /// turn works, whatever its tool calls (`agents-ui-reference-gaps`
    /// decision 4: a running call shimmers on its line); `Stopping…` while a cancel is on
    /// its way; none while it waits on a permission or once it is over.
    pub fn working_row(&self) -> Option<WorkingRow> {
        working_row(&self.session, &self.profile, self.list.facts().asks() + self.threads.asks().len(), self.threads.tasks())
    }
}

/// [`ChatModel::working_row`] of `session`, for the agent of `profile`,
/// with `asks` requests and questions waiting on the person and the
/// session's background `tasks`: the agent's own turn's row reads the name
/// of a running task of kind `turn` when there is one (OpenSpec change
/// `agents-air-background-work`, decision 7).
pub(super) fn working_row(session: &Session, profile: &str, asks: usize, tasks: &[BackgroundTask]) -> Option<WorkingRow> {
    match (session.phase(), session.life()) {
        (AgentPhase::Live(AgentState::Ready { .. }), SessionLife::Open) => {}
        (
            AgentPhase::Live(
                AgentState::Starting { .. }
                | AgentState::LoginRequired { .. }
                | AgentState::LoggingIn { .. }
                | AgentState::Failed { .. }
                | AgentState::Exited { .. }
                | AgentState::Lost { .. }
                | AgentState::Choosing { .. },
            )
            | AgentPhase::Connecting
            | AgentPhase::NotStarted(_)
            | AgentPhase::Lost { .. }
            | AgentPhase::Broken { .. },
            _,
        )
        | (AgentPhase::Live(AgentState::Ready { .. }), SessionLife::Ended) => return None,
    }
    match session.turn() {
        TurnState::Working => return Some(WorkingRow::Working),
        TurnState::Cancelling => return Some(WorkingRow::Stopping),
        TurnState::Blocked | TurnState::Idle | TurnState::Ended { .. } | TurnState::Failed { .. } => {}
    }
    // The agent's own turn (`agents-form-elicitation`, decision 14): none
    // while anything waits on the person, and none while a turn of
    // Brindle's waits on one.
    let waits = asks > 0 || matches!(session.turn(), TurnState::Blocked);
    match session.agent_turn() {
        AgentTurn::Running if !waits => {
            let turn = tasks.iter().rev().find(|task| task.kind == TaskKind::Turn && task.state == TaskState::Running);
            Some(match turn {
                Some(task) if !task.name.trim().is_empty() => WorkingRow::Task { name: task.name.clone().into() },
                Some(_) | None => WorkingRow::Agent { profile: profile.to_string().into() },
            })
        }
        AgentTurn::Stopping => Some(WorkingRow::Stopping),
        AgentTurn::Running | AgentTurn::Idle => None,
    }
}

impl ChatModel {

    /// What the zone's status reads the agent as doing (decision 10): the
    /// transcript's activity, but, while the agent is ready, `blocked`
    /// while a question waits whatever the turn (OpenSpec change
    /// `agents-form-elicitation`, decision 5), `working` while the agent
    /// runs a turn of its own, and after it ends `done`, or `idle` when the
    /// person stopped it (decision 14), until a turn of Brindle's moves on.
    pub(super) fn activity(&self) -> Activity {
        let ready = matches!(self.session.phase(), AgentPhase::Live(AgentState::Ready { .. }));
        let activity = self.session.activity();
        match activity {
            Activity::Blocked => return Activity::Blocked,
            Activity::Idle | Activity::Working | Activity::Done | Activity::Error if !ready => return activity,
            Activity::Idle | Activity::Working | Activity::Done | Activity::Error => {}
        }
        // A permission request never outlives its turn; a question can. A
        // subagent's request waits on the person whatever the main turn
        // does (`agents-breadcrumb-menus`, decision 4).
        if !self.list.facts().questions.is_empty() || !self.threads.asks().is_empty() {
            return Activity::Blocked;
        }
        match (self.session.agent_turn(), self.session.agent_turn_end()) {
            (AgentTurn::Running | AgentTurn::Stopping, _) => Activity::Working,
            (AgentTurn::Idle, Some(AgentTurnEnd::Done)) if !running(self.session.turn()) => Activity::Done,
            (AgentTurn::Idle, Some(AgentTurnEnd::Stopped)) if !running(self.session.turn()) => Activity::Idle,
            (AgentTurn::Idle, Some(AgentTurnEnd::Done | AgentTurnEnd::Stopped) | None) => activity,
        }
    }

    /// Whether a question waits while a turn, Brindle's or the agent's
    /// own, runs (OpenSpec change `agents-form-elicitation`, decision 10):
    /// a prompt sent then is queued until the turn ends, which the prompt
    /// input's placeholder and the queue row say. A question still waiting
    /// after its turn ended leaves the usual words, since a prompt then
    /// goes to the agent at once.
    pub fn question_holds_prompts(&self) -> bool {
        !self.list.facts().questions.is_empty() && self.turn_running()
    }

    /// The prompt input's placeholder: what it always reads, or, while
    /// [`Self::question_holds_prompts`], that a message now waits.
    pub fn prompt_placeholder(&self) -> &'static str {
        if self.question_holds_prompts() { QUESTION_PLACEHOLDER } else { PROMPT_PLACEHOLDER }
    }

    /// What a prompt waiting in the queue row waits for, when the row
    /// should say: while [`Self::question_holds_prompts`], the answer.
    pub fn queue_waits_for(&self) -> Option<&'static str> {
        self.question_holds_prompts().then_some(QUEUED_UNTIL_ANSWERED)
    }

    /// Whether closing or clearing the zone asks first
    /// ([`crate::agent::close`]): a busy agent does, but a login running
    /// doesn't count, since choosing again redoes all it holds (decision
    /// 7). So does a prompt on its way, before its turn shows (OpenSpec
    /// change `agents-enter-while-sending`).
    pub fn close_busy(&self) -> Option<AgentBusy> {
        if self.logging_in() {
            return None;
        }
        AgentBusy::of(self.shown_status()).or_else(|| self.prompt_on_its_way().then_some(AgentBusy::Working))
    }

    /// Whether choosing `option` answers permission request `entry`: it
    /// must be pending and offer that option.
    pub fn answer(&self, entry: EntryId, option: &str) -> bool {
        let pending = self.list.facts().pending.get(&entry).is_some_and(|pending| pending.buttons.iter().any(|id| id == option));
        pending && self.can_send()
    }

    /// The pending permission requests' buttons, in order, for the zone's
    /// focus stops: the pending set (OpenSpec change `agents-absorb-cost`,
    /// decision 7), at most the helper's 16.
    pub fn pending_permissions(&self) -> Vec<(EntryId, Vec<SharedString>)> {
        self.list.facts().pending.iter().map(|(id, pending)| (*id, pending.buttons.clone())).collect()
    }

    /// What waits for the person in what the zone shows: the permission
    /// requests and the questions of the main conversation, those of a
    /// subagent's that the main conversation shows, and those of the subagent
    /// shown, each by the log it is in and its entry there. The one place
    /// that says so, for whatever covers the conversation (the image view).
    pub fn asking(&self) -> BTreeSet<(Option<ThreadId>, EntryId)> {
        let own = |list: &ChatList| -> Vec<EntryId> {
            let facts = list.facts();
            facts.pending.keys().chain(facts.questions.keys()).copied().collect()
        };
        let main = own(&self.list).into_iter().map(|entry| (None, entry));
        let asks = self.threads.asks().iter().map(|ask| (Some(ask.thread), ask.entry));
        let thread = self.shown().thread();
        let shown = thread.into_iter().flat_map(|thread| own(self.shown_list()).into_iter().map(move |entry| (Some(thread), entry)));
        main.chain(asks).chain(shown).collect()
    }

    /// The reconnecting banner over the conversation.
    pub fn banner(&self, endpoint: &str) -> Option<String> {
        match self.session.link() {
            Link::Up => None,
            Link::Reconnecting => Some(format!("reconnecting to {endpoint}…")),
        }
    }

    /// The words an `error` notification gives.
    fn error_text(&self) -> String {
        match self.session.phase() {
            AgentPhase::Live(
                AgentState::LoginRequired { message, .. }
                | AgentState::Failed { message }
                | AgentState::Lost { message },
            ) => message.clone(),
            AgentPhase::Live(AgentState::Exited { code: Some(code), .. }) => format!("exited with status {code}"),
            AgentPhase::Live(AgentState::Exited { code: None, .. }) => "ended by a signal".into(),
            AgentPhase::Live(
                AgentState::Starting { .. } | AgentState::Ready { .. } | AgentState::LoggingIn { .. } | AgentState::Choosing { .. },
            ) => match self.session.turn()
            {
                // A refusal at a usage limit in its own words
                // (`agents-quota-status`, decision 5).
                TurnState::Failed { message, .. } => self.limit_failure(None).unwrap_or_else(|| message.clone()),
                TurnState::Ended { stop } => format!("the turn ended: {}", stop_word(stop)),
                TurnState::Idle | TurnState::Working | TurnState::Blocked | TurnState::Cancelling => "error".into(),
            },
            AgentPhase::Connecting | AgentPhase::NotStarted(_) | AgentPhase::Lost { .. } | AgentPhase::Broken { .. } => {
                "error".into()
            }
        }
    }

    /// What a blocked zone's notification asks for, and its body: the
    /// newest ask's, a question's ([`question_body`], OpenSpec change
    /// `agents-form-elicitation`) or a permission request's
    /// ([`Self::pending_body`]), with how many others wait.
    fn blocked_body(&self) -> (Asking, String) {
        let facts = self.list.facts();
        let newest_permission = facts.pending.keys().next_back();
        let newest_question = facts.questions.keys().next_back();
        let question = match (newest_question, newest_permission) {
            (Some(question), Some(permission)) if question > permission => Some(*question),
            (Some(question), None) => Some(*question),
            (Some(_) | None, Some(_)) | (None, None) => None,
        };
        let asked = question.and_then(|id| match self.held(id) {
            Some(Entry::Question { message, form, outcome: None, .. }) => Some((message, form)),
            Some(
                Entry::Question { outcome: Some(_), .. }
                | Entry::Permission { .. }
                | Entry::User { .. }
                | Entry::Agent { .. }
                | Entry::Thought { .. }
                | Entry::Relayed { .. }
                | Entry::Tool { .. }
                | Entry::Notice { .. }
                | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
                | Entry::Compaction { .. },
            )
            | None => None,
        });
        let waiting = facts.asks() + self.threads.asks().len();
        match asked {
            Some((message, form)) => {
                let titles: Vec<&str> = form.fields.iter().map(|field| field.label()).collect();
                (Asking::Question, question_body(message, &titles, waiting - 1))
            }
            // A subagent's request is the newest thing drawn, after the main
            // conversation's last entry, and names the subagent in its title
            // (`agents-breadcrumb-menus`, decision 4).
            None => match self.threads.ask_rows().last() {
                Some(row) => (Asking::Permission, ask_body(row, waiting - 1)),
                None => (Asking::Permission, self.pending_body()),
            },
        }
    }

    /// A permission notification's body (decision 6): the latest pending
    /// request's ([`permission_body`]), with its tool call's kind when the
    /// zone still holds that call, and how many others wait; `Waiting for
    /// permission` when none is pending.
    fn pending_body(&self) -> String {
        let latest = self.list.facts().pending.iter().next_back().and_then(|(id, pending)| match self.held(*id) {
            // The request shows its description (`agents-air-extensions`);
            // the notification keeps the title.
            Some(Entry::Permission { call, title, asks, options, outcome: None, description }) => {
                let tool = pending.tool.and_then(|tool| self.held(tool));
                let description = description.as_deref();
                let tool = Call::of(call.as_deref(), tool);
                let pending = Pending { heading: Heading::Title, title, description, asks: asks.as_ref(), call: tool };
                let request = asked::request(pending);
                // Its row may show the command beside a title that is it;
                // one line says it once.
                let says = if pending.titled_by_command() { Says::Shown } else { request.says };
                let line = asked_line(title, &says, request.directory.as_deref(), request.parameters);
                Some((call, line, options.as_slice()))
            }
            Some(
                Entry::Permission { outcome: Some(_), .. }
                | Entry::Question { .. }
                | Entry::User { .. }
                | Entry::Agent { .. }
                | Entry::Thought { .. } | Entry::Relayed { .. }
                | Entry::Tool { .. }
                | Entry::Notice { .. }
                | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
                | Entry::Compaction { .. },
            )
            | None => None,
        });
        let Some((call, title, options)) = latest else { return "Waiting for permission".into() };
        let kind = call.as_deref().and_then(|call| self.tool_kind(call));
        permission_body(&title, kind, &buttons(options), self.list.facts().asks() - 1)
    }

    /// The kind of tool call `call`, while the zone holds its entry.
    fn tool_kind(&self, call: &str) -> Option<ToolKind> {
        self.list.entries().iter().rev().find_map(|(_, entry)| match entry {
            Entry::Tool { call: own, kind, .. } if own == call => Some(*kind),
            Entry::Tool { .. }
            | Entry::User { .. }
            | Entry::Agent { .. }
            | Entry::Thought { .. } | Entry::Relayed { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => None,
        })
    }

    /// The notification for a shown status going from `prev` to `next`:
    /// on becoming `blocked`, `done` or `error` from another, never while
    /// replaying. Titled with [`notice_title`] (the profile, what it asks,
    /// the zone's title when it differs); the body is the permission's
    /// ([`permission_body`]), `Done`, or the failure's words.
    pub fn notice(&self, prev: Option<State>, next: Option<State>, replaying: bool) -> Option<AgentNotice> {
        if replaying || prev == next {
            return None;
        }
        let state = next?;
        let (asking, body) = match state {
            State::Blocked => self.blocked_body(),
            State::Done => (Asking::Permission, "Done".to_string()),
            State::Error => (Asking::Permission, self.error_text()),
            State::Idle | State::Working => return None,
        };
        Some(AgentNotice { title: notice_title(&self.profile, &self.title(), state, asking), body })
    }
}

#[cfg(test)]
mod tests {
    use crate::agent::transcript::{Asked, AskedCommand, AskedDir, AskedRun, Event, PermissionKind, PermissionOutcome, StopReason, ToolStatus};

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    /// `agents-form-elicitation` 4.3: a waiting question blocks the zone,
    /// past its turn's end, and its notice reads " needs an answer" with
    /// the message and the fields' titles; the newest ask, a question or a
    /// permission request, names the notice, counting the others. Its
    /// outcome ends the block, and the turn's end shows again.
    #[test]
    fn a_waiting_question_blocks_and_names_the_notice() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("hi")), turn(TurnState::Working)]);
        // The core blocks the turn as it adds the question.
        let absorbed = zone.feed(&[added(2, question(None, "Which size?\nPick one.")), turn(TurnState::Blocked)]);
        assert_eq!(
            absorbed.notice,
            Some(AgentNotice { title: "Fake needs an answer".into(), body: "Which size?\nSize · Name".into() })
        );
        assert_eq!(zone.model.shown_status(), Some(State::Blocked));
        assert!(zone.model.question_holds_prompts());
        assert_eq!(zone.model.prompt_placeholder(), QUESTION_PLACEHOLDER);
        assert_eq!(zone.model.queue_waits_for(), Some(QUEUED_UNTIL_ANSWERED));
        assert_eq!(zone.model.working_row(), None, "the card stands in for the working row");

        // A permission request after it: the newest ask names the notice.
        zone.feed(&[turn(TurnState::Ended { stop: StopReason::EndTurn })]);
        assert_eq!(zone.model.shown_status(), Some(State::Blocked), "a question outlives its turn");
        assert!(!zone.model.question_holds_prompts(), "a prompt now goes at once");
        assert_eq!(zone.model.prompt_placeholder(), PROMPT_PLACEHOLDER);
        assert_eq!(zone.model.queue_waits_for(), None);
        zone.feed(&[added(3, user("again")), turn(TurnState::Working)]);
        let absorbed = zone.feed(&[added(4, permission("Run cargo test?")), turn(TurnState::Blocked)]);
        assert_eq!(absorbed.notice, None, "blocked already");
        assert_eq!(zone.model.notice(Some(State::Working), Some(State::Blocked), false).unwrap().body, "Run cargo test?\nReject · Allow once · +1 more");
        zone.feed(&[added(5, question(None, "And the name?"))]);
        let notice = zone.model.notice(Some(State::Working), Some(State::Blocked), false).unwrap();
        assert_eq!((notice.title.as_str(), notice.body.as_str()), ("Fake needs an answer", "And the name?\nSize · Name · +2 more"));
        assert_eq!(zone.model.notice(Some(State::Working), Some(State::Blocked), true), None, "never from a replay");

        // Each outcome lifts one; the last one's ends the block.
        zone.feed(&[replied(5, crate::agent::transcript::QuestionOutcome::Cancelled)]);
        zone.feed(&[
            Event::Answered { id: EntryId(4), outcome: PermissionOutcome::Selected { option: "allow-once".into() } },
            turn(TurnState::Working),
        ]);
        assert_eq!(zone.model.shown_status(), Some(State::Blocked), "question 2 still waits");
        zone.feed(&[replied(2, crate::agent::transcript::QuestionOutcome::Skipped)]);
        assert_eq!(zone.model.shown_status(), Some(State::Working));
        let absorbed = zone.feed(&[turn(TurnState::Ended { stop: StopReason::EndTurn })]);
        assert_eq!(absorbed.notice.map(|notice| notice.body), Some("Done".to_string()));
    }

    /// `agents-form-elicitation` 4.6 (decision 14): the agent's own turn
    /// shows working, its row naming the profile, and ends done; one
    /// stopped shows stopping and ends idle; Brindle's own turn's row wins
    /// while both run; a question waiting in it stands in for the row.
    #[test]
    fn the_agents_own_turn_shows_working_and_ends() {
        use crate::agent::transcript::AgentTurn;
        let mut zone = Zone::ready();
        assert_eq!(zone.model.working_row(), None);
        let absorbed = zone.feed(&[agent_turn(AgentTurn::Running)]);
        assert_eq!(absorbed.notice, None);
        assert_eq!(zone.model.shown_status(), Some(State::Working));
        assert_eq!(zone.model.working_row(), Some(WorkingRow::Agent { profile: "Fake".into() }));
        assert_eq!(WorkingRow::Agent { profile: "Fake".into() }.text(), "Fake is working");
        assert!(zone.model.cancel());
        let absorbed = zone.feed(&[agent_turn(AgentTurn::Idle)]);
        assert_eq!(absorbed.notice, Some(AgentNotice { title: "Fake".into(), body: "Done".into() }));
        assert_eq!(zone.model.shown_status(), Some(State::Done));

        zone.feed(&[agent_turn(AgentTurn::Running), agent_turn(AgentTurn::Stopping)]);
        assert_eq!(zone.model.working_row(), Some(WorkingRow::Stopping));
        // The agent may never end it (`agents-stop-own-turn`).
        assert!(zone.model.cancel(), "it can be stopped again");
        let absorbed = zone.feed(&[agent_turn(AgentTurn::Idle)]);
        assert_eq!(absorbed.notice, None);
        assert_eq!(zone.model.shown_status(), Some(State::Idle));

        // Brindle's turn and the agent's at once: Brindle's row.
        zone.feed(&[added(1, user("hi")), turn(TurnState::Working), agent_turn(AgentTurn::Running)]);
        assert_eq!(zone.model.working_row(), Some(WorkingRow::Working));
        zone.feed(&[turn(TurnState::Ended { stop: StopReason::EndTurn })]);
        assert_eq!(zone.model.working_row(), Some(WorkingRow::Agent { profile: "Fake".into() }));
        assert_eq!(zone.model.shown_status(), Some(State::Working), "the agent's turn still runs");
        zone.feed(&[added(2, question(None, "Which size?"))]);
        assert_eq!(zone.model.working_row(), None, "the question stands in for the row");
        assert!(zone.model.question_holds_prompts(), "the agent's turn runs");
        assert_eq!(zone.model.shown_status(), Some(State::Blocked));
    }

    /// `agents-air-background-work` 5.3 (decision 7): a running task of
    /// kind `turn` names the agent's own turn's row; none once it ends.
    #[test]
    fn a_turn_task_names_the_agents_own_working_row() {
        use crate::agent::transcript::{AgentTurn, BackgroundTask, Event, TaskKind, TaskState};
        let task = |state| Event::Task {
            task: BackgroundTask {
                id: "autonomous-turn-1".into(),
                thread: None,
                name: "Claude is working".into(),
                kind: TaskKind::Turn,
                description: None,
                summary: None,
                output: None,
                call: None,
                state,
                stoppable: false,
            },
        };
        let mut zone = Zone::ready();
        zone.feed(&[task(TaskState::Running), agent_turn(AgentTurn::Running)]);
        let row = zone.model.working_row();
        assert_eq!(row, Some(WorkingRow::Task { name: "Claude is working".into() }));
        assert_eq!(row.as_ref().map(WorkingRow::text).as_deref(), Some("Claude is working"));
        zone.feed(&[task(TaskState::Completed), agent_turn(AgentTurn::Idle)]);
        assert_eq!(zone.model.working_row(), None);
        // A turn of the agent's own with no task: the profile's words.
        zone.feed(&[agent_turn(AgentTurn::Running)]);
        assert_eq!(zone.model.working_row(), Some(WorkingRow::Agent { profile: "Fake".into() }));
    }

    /// `agents-zone-attention` decision 4 (the spec's "Rejects come
    /// first"): the buttons are reject kinds first, then allow kinds, each
    /// in the agent's order; the dump's entry line keeps the agent's order.
    #[test]
    fn a_permissions_rejects_come_first() {
        let entry = Entry::Permission {
            call: None,
            title: "Run cargo test?".into(),
            description: None,
            asks: None,
            options: vec![
                option("allow-always", "Always allow", PermissionKind::AllowAlways),
                option("allow-once", "Allow once", PermissionKind::AllowOnce),
                option("reject-once", "Reject", PermissionKind::RejectOnce),
                option("reject-always", "Never", PermissionKind::RejectAlways),
            ],
            outcome: None,
        };
        let blocks = drawn(EntryId(1), &entry, false);
        let [Block { body: BlockBody::Permission { options, .. }, .. }] = blocks.as_slice() else { panic!("{blocks:?}") };
        let names: Vec<&str> = options.iter().map(|o| o.name.as_ref()).collect();
        assert_eq!(names, ["Reject", "Never", "Always allow", "Allow once"]);
        let model = ChatModel::new("Fake", None);
        assert_eq!(
            model.entry_line(EntryId(1), &entry),
            "permission options=allow-always:\"Always allow\"|allow-once:\"Allow once\"|reject-once:\"Reject\"|reject-always:\"Never\" outcome=pending \"Run cargo test?\""
        );
    }

    /// Decision 8: an answer names a pending request's option; an answered
    /// request takes none.
    #[test]
    fn permissions_are_answered_once() {
        let mut zone = Zone::ready();
        zone.feed(&[turn(TurnState::Blocked), added(1, permission("Run cargo test?"))]);
        assert!(zone.model.answer(EntryId(1), "allow-once"));
        assert!(!zone.model.answer(EntryId(1), "allow-always"), "not offered");
        assert!(!zone.model.answer(EntryId(9), "allow-once"), "no such entry");
        assert_eq!(zone.model.pending_permissions(), [(EntryId(1), vec!["reject-once".into(), "allow-once".into()])]);
        zone.model.sent(1, Sent::Answer(EntryId(1)));
        assert_eq!(zone.model.replied(1, Ok(())), Replied::Nothing, "the outcome comes as an event");
        zone.feed(&[Event::Answered { id: EntryId(1), outcome: PermissionOutcome::Selected { option: "allow-once".into() } }]);
        assert!(!zone.model.answer(EntryId(1), "allow-once"), "answered");
        assert!(zone.model.pending_permissions().is_empty());
        assert!(zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW).contains("outcome=selected:allow-once"));
    }

    /// Decision 10: the shown status is the activity's while live, with
    /// `done` and `error` dropped once the user types, until it changes.
    #[test]
    fn the_shown_status_and_the_seen_rule() {
        let mut zone = Zone::new(None);
        assert_eq!(zone.model.shown_status(), None, "connecting");
        assert_eq!(zone.feed(&[agent_state(AgentState::starting())]).status, Some(Some(State::Working)));
        zone.feed(&[ready()]);
        assert_eq!(zone.model.shown_status(), Some(State::Idle));
        assert_eq!(zone.model.seen(), None, "idle isn't dropped");
        zone.feed(&[turn(TurnState::Working)]);
        let absorbed = zone.feed(&[turn(TurnState::Ended { stop: StopReason::EndTurn })]);
        assert_eq!(absorbed.status, Some(Some(State::Done)));
        assert_eq!(zone.model.seen(), Some(None));
        assert_eq!(zone.model.seen(), None);
        assert_eq!(zone.feed(&[added(1, agent("more"))]).status, None, "the activity didn't change");
        assert_eq!(zone.feed(&[turn(TurnState::Working)]).status, Some(Some(State::Working)));
        assert_eq!(zone.feed(&[turn(TurnState::Ended { stop: StopReason::EndTurn })]).status, Some(Some(State::Done)));
        assert_eq!(zone.model.lost("gone").status, Some(None), "no status outside live");
    }

    /// Decision 10: notices on becoming blocked, done or error, never from
    /// a replay, titled with the profile's name, what it asks and the
    /// zone's title when it differs (`agents-zone-attention` decision 6).
    #[test]
    fn notices_on_blocked_done_and_error() {
        let mut zone = Zone::ready();
        zone.feed(&[turn(TurnState::Working)]);
        let absorbed = zone.feed(&[turn(TurnState::Blocked), added(1, permission("Run cargo test?"))]);
        // The profile's name, not the agent's own; the call isn't held, so
        // no kind word.
        assert_eq!(
            absorbed.notice,
            Some(AgentNotice { title: "Fake needs permission".into(), body: "Run cargo test?\nReject · Allow once".into() })
        );
        zone.feed(&[titled(Some("Hello.txt file creation"))]);
        let absorbed = zone.feed(&[turn(TurnState::Ended { stop: StopReason::EndTurn })]);
        assert_eq!(
            absorbed.notice,
            Some(AgentNotice { title: "Fake — Hello.txt file creation".into(), body: "Done".into() })
        );
        let absorbed = zone.feed(&[turn(TurnState::failed("rate limited"))]);
        assert_eq!(
            absorbed.notice,
            Some(AgentNotice { title: "Fake — Hello.txt file creation".into(), body: "rate limited".into() })
        );
        assert_eq!(zone.feed(&[turn(TurnState::Working)]).notice, None, "working raises none");

        let mut unnamed = Zone::new(None);
        let absorbed = unnamed.feed(&[agent_state(AgentState::Failed { message: "bad".into() })]);
        assert_eq!(absorbed.notice, Some(AgentNotice { title: "Fake".into(), body: "bad".into() }));
        assert_eq!(unnamed.model.notice(Some(State::Working), Some(State::Error), true), None, "replaying");

        let mut replayed = Zone::new(None);
        let absorbed = replayed.replay(&[ready(), turn(TurnState::Ended { stop: StopReason::EndTurn })]);
        assert_eq!(absorbed.status, Some(Some(State::Done)));
        assert_eq!(absorbed.notice, None, "a replay raises nothing");
    }

    /// `agents-zone-attention` decision 2: the working row for every turn,
    /// a tool call in progress after or before the latest user message, a
    /// completed one, a cancel, and the phases and an ended session that
    /// show none.
    #[test]
    fn the_working_row_follows_the_turn() {
        let tool = |id: u64, call: &str, title: &str, status| {
            added(id, Entry::tool(call.into(), title.into(), ToolKind::Read, status))
        };
        // The row after `feed`, and whether the feed's last splice is the
        // row's (at the block count): `Some(true)` inserted, `Some(false)`
        // removed.
        let fed = |zone: &mut Zone, events: &[Event]| {
            let absorbed = zone.feed(events);
            let len = zone.model.blocks().len();
            let splice = match absorbed.splices.last() {
                Some(Splice { range, count: 1 }) if *range == (len..len) => Some(true),
                Some(Splice { range, count: 0 }) if *range == (len..len + 1) => Some(false),
                Some(_) | None => None,
            };
            (zone.model.working_row(), splice)
        };
        let mut zone = Zone::ready();
        assert_eq!(zone.model.working_row(), None, "idle");
        assert_eq!(fed(&mut zone, &[added(1, user("hi")), turn(TurnState::Working)]), (Some(WorkingRow::Working), Some(true)));
        assert_eq!(WorkingRow::Working.text(), "Working…");
        // A call running or pending leaves the row's words as they were
        // (`agents-ui-reference-gaps` decision 4), but the list's row goes:
        // the live step group's summary stands for it (`agents-tool-steps`
        // decision 3).
        let row = fed(&mut zone, &[tool(2, "c1", "Read main.rs", ToolStatus::InProgress)]);
        assert_eq!(row, (Some(WorkingRow::Working), Some(false)), "a call in progress");
        zone.feed(&[tool(3, "c2", "Edit", ToolStatus::Pending)]);
        assert_eq!(zone.model.working_row(), Some(WorkingRow::Working), "a pending call");
        assert_eq!(fed(&mut zone, &[tool_completed(2)]).0, Some(WorkingRow::Working), "a completed call");
        assert_eq!(fed(&mut zone, &[turn(TurnState::Blocked)]).0, None, "a permission waits");
        assert_eq!(fed(&mut zone, &[turn(TurnState::Working)]).0, Some(WorkingRow::Working));
        assert_eq!(fed(&mut zone, &[turn(TurnState::Cancelling)]).0, Some(WorkingRow::Stopping));
        assert_eq!(WorkingRow::Stopping.text(), "Stopping…");
        // The reply streams: the row comes back after it.
        let row = fed(&mut zone, &[added(4, agent("Done."))]);
        assert_eq!(row, (Some(WorkingRow::Stopping), Some(true)), "the reply");
        let row = fed(&mut zone, &[turn(TurnState::Ended { stop: StopReason::Cancelled })]);
        assert_eq!(row, (None, Some(false)), "the turn ended");
        assert_eq!(fed(&mut zone, &[turn(TurnState::Ended { stop: StopReason::EndTurn })]), (None, None), "unchanged");

        // A call in progress before the latest user message isn't this
        // turn's.
        let mut next = Zone::ready();
        next.feed(&[tool(1, "c1", "Old", ToolStatus::InProgress), added(2, user("again")), turn(TurnState::Working)]);
        assert_eq!(next.model.working_row(), Some(WorkingRow::Working));
        assert_eq!(fed(&mut next, &[turn(TurnState::failed("x"))]), (None, Some(false)), "failed");
        next.feed(&[turn(TurnState::Idle)]);
        assert_eq!(next.model.working_row(), None);

        // Working, but the session ended or the agent isn't ready.
        let mut ended = Zone::ready();
        ended.feed(&[turn(TurnState::Working)]);
        assert_eq!(ended.model.ended().splices, [Splice { range: 0..1, count: 0 }], "an ended session");
        assert_eq!(ended.model.working_row(), None);
        for phase in every_phase() {
            let mut model = ChatModel::new("Fake", None);
            model.session.set_turn(TurnState::Working);
            let ready = matches!(phase, AgentPhase::Live(AgentState::Ready { .. }));
            model.session.set_phase(phase.clone());
            assert_eq!(model.working_row().is_some(), ready, "{phase:?}");
        }
    }

    /// `agents-zone-attention` decision 6: the words of a notification's
    /// title and a permission's body.
    #[test]
    fn notification_words() {
        use Asking::{Permission, Question};
        assert_eq!(notice_title("Fake", "Fake", State::Blocked, Permission), "Fake needs permission");
        assert_eq!(
            notice_title("Fake", "Hello.txt file creation", State::Blocked, Permission),
            "Fake needs permission — Hello.txt file creation"
        );
        // `agents-form-elicitation`: a question needs an answer.
        assert_eq!(notice_title("Fake", "Fake", State::Blocked, Question), "Fake needs an answer");
        assert_eq!(notice_title("Fake", "Build", State::Blocked, Question), "Fake needs an answer — Build");
        assert_eq!(notice_title("Fake", "Fake", State::Done, Question), "Fake");
        assert_eq!(notice_title("Fake", "Fake", State::Done, Permission), "Fake");
        assert_eq!(notice_title("Fake", "Hello.txt file creation", State::Done, Permission), "Fake — Hello.txt file creation");
        assert_eq!(notice_title("Fake", "Build", State::Error, Permission), "Fake — Build");
        assert_eq!(notice_title("Fake", " ", State::Error, Permission), "Fake");

        // The spec's "Two fields": the message's first line, then the
        // fields' titles, and how many more wait.
        assert_eq!(question_body("Which database?", &["Engine", "Version"], 0), "Which database?\nEngine · Version");
        assert_eq!(question_body("Which database?\nPick one.", &["Engine"], 2), "Which database?\nEngine · +2 more");
        assert_eq!(question_body("Go on?", &[], 0), "Go on?");
        assert_eq!(question_body("", &[], 1), "\n+1 more");

        let words: Vec<Option<&str>> = [
            ToolKind::Read,
            ToolKind::Edit,
            ToolKind::Delete,
            ToolKind::Move,
            ToolKind::Search,
            ToolKind::Execute,
            ToolKind::Think,
            ToolKind::Fetch,
            ToolKind::SwitchMode,
            ToolKind::Other,
        ]
        .into_iter()
        .map(kind_word)
        .collect();
        assert_eq!(
            words,
            [
                Some("Read"),
                Some("Edit"),
                Some("Delete"),
                Some("Move"),
                Some("Search"),
                Some("Command"),
                Some("Think"),
                Some("Fetch"),
                Some("Mode"),
                None
            ]
        );

        let row = |names: &[&str]| -> Vec<PermissionButton> {
            names
                .iter()
                .map(|name| PermissionButton {
                    id: name.to_string().into(),
                    name: name.to_string().into(),
                    kind: PermissionKind::AllowOnce,
                    cut: false,
                })
                .collect()
        };
        assert_eq!(
            permission_body("cargo test", Some(ToolKind::Execute), &row(&["Reject", "Allow once"]), 0),
            "Command: cargo test\nReject · Allow once"
        );
        assert_eq!(permission_body("Use the network?", None, &row(&["Deny", "Allow"]), 0), "Use the network?\nDeny · Allow");
        assert_eq!(permission_body("x", Some(ToolKind::Other), &row(&["Reject"]), 0), "x\nReject");
        assert_eq!(
            permission_body("cargo test", Some(ToolKind::Execute), &row(&["Reject", "Allow once"]), 1),
            "Command: cargo test\nReject · Allow once · +1 more"
        );
        assert_eq!(permission_body("x", None, &[], 0), "x");
        assert_eq!(permission_body("x", None, &[], 2), "x\n+2 more");
    }

    /// The spec's "A command" and "More requests waiting": the body names
    /// the held tool call's kind and the row's options, and the requests
    /// waiting beside the latest; a trimmed call is worded without a kind.
    #[test]
    fn a_permission_notice_gives_the_context() {
        let tool = |call: &str, kind| {
            added(2, Entry::tool(call.into(), "cargo test".into(), kind, ToolStatus::Pending))
        };
        let asking = |id: u64, call: &str, title: &str| {
            added(
                id,
                Entry::Permission {
                    call: Some(call.into()),
                    title: title.into(),
                    description: None,
                    asks: None,
                    options: vec![
                        option("allow-once", "Allow once", PermissionKind::AllowOnce),
                        option("reject-once", "Reject", PermissionKind::RejectOnce),
                    ],
                    outcome: None,
                },
            )
        };
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("hi")), turn(TurnState::Working), tool("call_2", ToolKind::Execute)]);
        let absorbed = zone.feed(&[turn(TurnState::Blocked), asking(3, "call_2", "cargo test")]);
        assert_eq!(absorbed.notice.unwrap().body, "Command: cargo test\nReject · Allow once");

        let mut two = Zone::ready();
        two.feed(&[added(1, user("hi")), turn(TurnState::Working), tool("call_2", ToolKind::Edit)]);
        let absorbed =
            two.feed(&[turn(TurnState::Blocked), asking(3, "call_2", "Write a.txt"), asking(4, "call_9", "Run it")]);
        // The later names a call the zone doesn't hold: no kind word.
        assert_eq!(absorbed.notice.unwrap().body, "Run it\nReject · Allow once · +1 more");

        // `agents-permission-command`: a command the title doesn't hold
        // follows it on the one line, cut past 200 characters, with its
        // directory; nothing in it reorders the line. Neither the title's
        // breaks (`agents-permission-row-order`) nor its length push the
        // command away or make a line of options.
        let long = "x".repeat(300);
        let cut = format!("{}…", "x".repeat(199));
        for (title, text, cwd, line) in [
            ("Run command?", "npm publish", None, "Command: Run command? — npm publish".to_string()),
            (
                "Run command?",
                "make\nmake\u{202e} install",
                Some("/srv/app"),
                "Command: Run command? — make ↵ make⟨U+202E⟩ install (in /srv/app)".into(),
            ),
            ("Run command?", &long, None, format!("Command: Run command? — {cut}")),
            ("Run ls\nAllow · Reject", "rm -rf x", None, "Command: Run ls ↵ Allow · Reject — rm -rf x".into()),
            (&long, "rm -rf x", None, format!("Command: {cut} — rm -rf x")),
        ] {
            let text = text.to_string();
            let Event::Added { id, entry: Entry::Permission { call, title, description, options, outcome, .. } } =
                asking(3, "call_2", title)
            else {
                unreachable!()
            };
            let cwd = cwd.map(|path| AskedDir { path: path.to_string(), session: false });
            let asks = Some(Asked { by_hand: None, run: Some(AskedRun::Command(AskedCommand { text, cwd, cut: false })), input: None });
            let entry = Entry::Permission { call, title, description, asks, options, outcome };
            let mut zone = Zone::ready();
            zone.feed(&[added(1, user("hi")), turn(TurnState::Working), tool("call_2", ToolKind::Execute)]);
            let absorbed = zone.feed(&[turn(TurnState::Blocked), Event::Added { id, entry }]);
            assert_eq!(absorbed.notice.unwrap().body, format!("{line}\nReject · Allow once"));
        }
        // The security review's 1 and 4: other parameters, and a command
        // that is there but can't be read, are said too.
        for (input, command, line) in [
            (r#"{"command": "cargo test", "sandbox": "off"}"#, Some("cargo test"), "Command: cargo test (with other parameters)"),
            (r#"{"command": ["cargo", "test"]}"#, None, "Command: cargo test (Brindle can't tell which command)"),
        ] {
            let mut call = tool("call_2", ToolKind::Execute);
            if let Event::Added { entry: Entry::Tool { input: own, .. }, .. } = &mut call {
                *own = Some(input.into());
            }
            let mut ask = asking(3, "call_2", "cargo test");
            if let Event::Added { entry: Entry::Permission { asks, .. }, .. } = &mut ask {
                let run = match command {
                    Some(text) => AskedRun::Command(AskedCommand { text: text.into(), cwd: None, cut: false }),
                    None => AskedRun::Unread,
                };
                *asks = Some(Asked { by_hand: None, run: Some(run), input: Some(input.into()) });
            }
            let mut zone = Zone::ready();
            zone.feed(&[added(1, user("hi")), turn(TurnState::Working), call]);
            let absorbed = zone.feed(&[turn(TurnState::Blocked), ask]);
            assert_eq!(absorbed.notice.unwrap().body, format!("{line}\nReject · Allow once"));
        }

        let mut none = Zone::ready();
        none.feed(&[turn(TurnState::Working)]);
        let absorbed = none.feed(&[turn(TurnState::Blocked)]);
        assert_eq!(absorbed.notice.unwrap().body, "Waiting for permission");
    }

    fn subagent(thread: u32, name: &str) -> Event {
        use crate::agent::transcript::{Child, ChildState, ThreadId};
        Event::Child {
            child: Child { thread: ThreadId(thread), parent: None, name: name.into(), task: String::new(), call: None, state: ChildState::Running },
        }
    }

    /// A pending request of subagent `thread`'s entry `entry`, naming the
    /// call `c1` (which no list holds, so it has no tool kind).
    fn asked(thread: u32, entry: u64, title: &str) -> Event {
        use crate::agent::transcript::{Ask, PermissionOption, ThreadId};
        Event::Asked(Box::new(Ask {
            thread: ThreadId(thread),
            entry: EntryId(entry),
            request: Entry::Permission {
                call: Some("c1".into()),
                title: title.into(),
                description: None,
                asks: None,
                options: vec![PermissionOption { id: "allow".into(), name: "Allow".into(), kind: PermissionKind::AllowOnce, cut: false }],
                outcome: None,
            },
            call: None,
        }))
    }

    fn settled(thread: u32, entry: u64) -> Event {
        Event::AskSettled { thread: crate::agent::transcript::ThreadId(thread), entry: EntryId(entry) }
    }

    /// `agents-breadcrumb-menus` 4.3 and 4.4 (decision 4): a subagent's
    /// request blocks the zone after the main turn has ended, notifies once
    /// with the subagent named and the others counted, and ends the block
    /// when each is settled; a replay notifies nothing.
    #[test]
    fn a_subagents_ask_blocks_the_zone_and_names_the_subagent() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), subagent(1, "Explore"), subagent(2, "Plan"), turn(TurnState::Ended { stop: StopReason::EndTurn })]);
        assert_eq!(zone.model.shown_status(), Some(State::Done), "the main turn ended");
        let absorbed = zone.feed(&[asked(1, 3, "npm test"), asked(2, 3, "rm -r build")]);
        assert_eq!(zone.model.shown_status(), Some(State::Blocked), "after the main turn's end");
        let notice = absorbed.notice.expect("it notifies");
        assert_eq!(notice.title, "Fake needs permission");
        assert_eq!(notice.body, "Plan asks: rm -r build\nAllow · +1 more", "the newest, its subagent named, one other");
        assert_eq!(zone.model.notice(Some(State::Working), Some(State::Blocked), true), None, "never from a replay");
        assert_eq!(zone.model.asks().len(), 2);

        // Each settles on its own; the last ends the block.
        zone.feed(&[settled(2, 3)]);
        assert_eq!(zone.model.shown_status(), Some(State::Blocked), "one still waits");
        let body = zone.model.notice(Some(State::Working), Some(State::Blocked), false).unwrap().body;
        assert_eq!(body, "Explore asks: npm test\nAllow", "the other names its own subagent, none more");
        zone.feed(&[settled(1, 3)]);
        assert_eq!(zone.model.shown_status(), Some(State::Done));
    }

    /// OpenSpec change `agents-permission-command`: a subagent's request in
    /// the main conversation says its command, directory and other
    /// parameters in the notification and the dump, as its own does.
    #[test]
    fn a_subagents_ask_says_its_command() {
        use crate::agent::transcript::{Asked, AskedCommand, AskedDir, AskedRun};
        let mut zone = Zone::ready();
        let mut event = asked(1, 3, "Run command?");
        let Event::Asked(ask) = &mut event else { unreachable!() };
        let Entry::Permission { asks, .. } = &mut ask.request else { unreachable!() };
        let command = AskedCommand { text: "npm publish".into(), cwd: Some(AskedDir { path: "/srv/app".into(), session: false }), cut: false };
        let input = Some(r#"{"command": "npm publish", "force": true}"#.into());
        *asks = Some(Asked { by_hand: None, run: Some(AskedRun::Command(command)), input });
        let Entry::Tool { call, title, status, .. } = in_progress("c1", Vec::new()) else { unreachable!() };
        ask.call = Some(Entry::tool(call, title, ToolKind::Execute, status));
        let notice = zone.feed(&[added(1, user("go")), subagent(1, "Explore"), event]).notice.expect("it notifies");
        assert_eq!(
            notice.body,
            "Command: Explore asks: Run command? \u{2014} npm publish (in /srv/app) (with other parameters)\nAllow"
        );
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let line = dump.lines().find(|line| line.starts_with("--- ask ")).expect("its line");
        assert_eq!(
            line,
            "--- ask thread=1 entry=3 title=\"Explore asks: Run command?\" options=[\"Allow\"] detail=4 \
             command=\"npm publish\" cwd=\"/srv/app\" parameters=yes"
        );
    }

    /// 4.3: two subagents' requests with the same entry number are two rows
    /// in the main conversation's tail, oldest first, before its working row;
    /// they go with their requests.
    #[test]
    fn two_subagents_asks_are_two_rows_in_the_main_tail() {
        use crate::agent::transcript::ThreadId;
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), subagent(1, "Explore"), subagent(2, "Plan"), turn(TurnState::Working)]);
        assert_eq!(zone.model.working_row(), Some(WorkingRow::Working));
        zone.feed(&[asked(2, 3, "rm -r build"), asked(1, 3, "npm test")]);
        let tail: Vec<(u32, u64)> = zone
            .model
            .tail_of(Which::Main)
            .iter()
            .filter_map(|item| match item {
                TailItem::Ask { thread, entry, .. } => Some((thread.0, entry.0)),
                TailItem::Working | TailItem::Step(..) => None,
            })
            .collect();
        assert_eq!(tail, [(2, 3), (1, 3)], "oldest first");
        // The main turn still runs, and its row follows the requests.
        assert_eq!(zone.model.working_row(), Some(WorkingRow::Working));
        assert_eq!(zone.model.tail_of(Which::Main).last(), Some(&TailItem::Working), "after the requests");
        assert!(zone.model.ask_rows().iter().all(|row| row.thread != ThreadId(0)));
        let titles: Vec<String> = zone
            .model
            .ask_rows()
            .iter()
            .map(|row| match &row.block.body {
                BlockBody::Permission { title, .. } => title.to_string(),
                _ => String::new(),
            })
            .collect();
        assert_eq!(titles, ["Plan asks: rm -r build", "Explore asks: npm test"]);
        // The dump (task 4.6) says each, oldest first, as drawn.
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let asks: Vec<&str> = dump.lines().filter(|line| line.starts_with("--- ask ")).collect();
        assert_eq!(
            asks,
            [
                r#"--- ask thread=2 entry=3 title="Plan asks: rm -r build" options=["Allow"] detail=1 details=incomplete"#,
                r#"--- ask thread=1 entry=3 title="Explore asks: npm test" options=["Allow"] detail=1 details=incomplete"#,
            ]
        );
        // Answering one, only a person's press (the entry point is the
        // button's own), is offered for the held option alone.
        assert!(zone.model.answer_ask(ThreadId(2), EntryId(3), "allow"));
        assert!(!zone.model.answer_ask(ThreadId(2), EntryId(3), "nope"), "an option the request doesn't offer");
        assert!(!zone.model.answer_ask(ThreadId(3), EntryId(3), "allow"), "a request nobody asked");
        zone.feed(&[settled(1, 3), settled(2, 3)]);
        assert!(zone.model.tail_of(Which::Main).iter().all(|item| !matches!(item, TailItem::Ask { .. })), "gone with the requests");
        assert_eq!(zone.model.working_row(), Some(WorkingRow::Working), "the working row is back");
    }
}
