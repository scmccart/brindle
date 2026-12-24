//! The work an agent session does beside its main conversation (OpenSpec
//! change `agents-air-background-work`): subagent conversations, the
//! background tasks the agent publishes, and its goal. Each is session
//! state of the main transcript, set whole by its event, as plans are.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{Entry, EntryId};

/// A subagent conversation's number within its agent session (design
/// decision 3): from 1 in the order the agent announced them, never given
/// again, a clear included (`types R3`). On the wire, a message's optional
/// `thread` is this number; left out, it names the main conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ThreadId(pub u32);

impl ThreadId {
    /// The first subagent's number.
    pub const FIRST: Self = Self(1);

    /// The number after this one; the last one stays put.
    pub fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

impl fmt::Display for ThreadId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// One conversation of an agent session: the main one, or a subagent's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Thread {
    Main,
    Child(ThreadId),
}

impl Thread {
    /// The thread a message's optional `thread` names.
    pub fn of(thread: Option<ThreadId>) -> Self {
        thread.map_or(Self::Main, Self::Child)
    }

    /// The subagent's number, or `None` for the main conversation: what a
    /// message carries as its optional `thread`.
    pub fn child(self) -> Option<ThreadId> {
        match self {
            Self::Main => None,
            Self::Child(thread) => Some(thread),
        }
    }
}

/// A subagent the agent started (design decision 4): its conversation's
/// number, the conversation that started it (`None`, the main one), its
/// name and task, both as it was started with (OpenSpec change
/// `agents-start-line-first-task`; an earlier build's record may hold a
/// later task), the tool call in its parent's log that started it once
/// linked, and its state. The producer keeps `name` and `task` within its
/// field bound. Every held subagent has a log (OpenSpec change
/// `agents-breadcrumb-menus`, decision 5), so nothing here says whether
/// one is kept; a record written before that carries a `log` field, which
/// is ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Child {
    pub thread: ThreadId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<ThreadId>,
    pub name: String,
    pub task: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<EntryId>,
    pub state: ChildState,
}

/// A subagent's permission request that waits on a person, as the main
/// conversation is told of it (OpenSpec change `agents-breadcrumb-menus`,
/// decision 4). It is answered by naming its `thread` and its `entry` in
/// that thread's log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub thread: ThreadId,
    pub entry: EntryId,
    /// The request, an [`Entry::Permission`] with no outcome.
    pub request: Entry,
    /// The tool call it asks about, an [`Entry::Tool`], while the
    /// subagent's log holds it: the command or the change the person
    /// allows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<Entry>,
}

impl Ask {
    /// Whether `request` is a permission no one has answered and `call`,
    /// when given, a tool call: the only ask the fold takes.
    pub fn is_pending(&self) -> bool {
        let call = match &self.call {
            None => true,
            Some(call) => matches!(call, Entry::Tool { .. }),
        };
        call && matches!(self.request, Entry::Permission { outcome: None, .. })
    }
}

/// Where a subagent is. `Blocked` is the server's, never the agent's: the
/// subagent's log holds a permission request no one has answered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ChildState {
    Running,
    Blocked,
    Ended { end: ChildEnd },
}

impl ChildState {
    /// Whether the subagent still works: running or blocked.
    pub fn is_live(&self) -> bool {
        match self {
            Self::Running | Self::Blocked => true,
            Self::Ended { .. } => false,
        }
    }
}

/// How a subagent ended, as the agent said; `Disconnected` also when the
/// agent stopped while it ran, and an end Brindle doesn't know keeps its
/// name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "end", rename_all = "snake_case")]
pub enum ChildEnd {
    Completed,
    Failed,
    Cancelled,
    Disconnected,
    Other { name: String },
}

/// A task the agent runs in the background (decision 7): its id, the
/// subagent conversation it was published on (`None`, the main one), its
/// name, kind, description, summary and output file as the agent last said
/// them, the tool call in its conversation's log once known, its state, and
/// whether the agent can stop it. The producer keeps the strings within its
/// field bound.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundTask {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<ThreadId>,
    pub name: String,
    pub kind: TaskKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<EntryId>,
    pub state: TaskState,
    #[serde(default, skip_serializing_if = "crate::event::is_false")]
    pub stoppable: bool,
}

/// What a background task is: a command, a workflow, a monitor, a task, the
/// agent's own turn, or a kind Brindle doesn't know, by its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TaskKind {
    Shell,
    Workflow,
    Monitor,
    Task,
    Turn,
    Other { name: String },
}

impl TaskKind {
    /// Its name in the dump and a menu row: the agent's own for `Other`.
    pub fn name(&self) -> &str {
        match self {
            Self::Shell => "shell",
            Self::Workflow => "workflow",
            Self::Monitor => "monitor",
            Self::Task => "task",
            Self::Turn => "turn",
            Self::Other { name } => name,
        }
    }
}

/// Where a background task is. `Lost` is the server's: the agent stopped
/// while the task ran or was paused, and can no longer say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    Running,
    Paused,
    Completed,
    Failed,
    Stopped,
    Lost,
}

impl TaskState {
    /// Whether the task still works: running or paused.
    pub fn is_live(self) -> bool {
        match self {
            Self::Running | Self::Paused => true,
            Self::Completed | Self::Failed | Self::Stopped | Self::Lost => false,
        }
    }

    /// Its name in the dump and a menu row.
    pub fn name(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
            Self::Lost => "lost",
        }
    }
}

/// The agent's goal (decision 12): the objective, its status, the tokens it
/// used, its token budget and the seconds it ran when the agent says them
/// (Codex does, Claude doesn't), and which of the actions the agent
/// advertised for it. The producer keeps `objective` within its field
/// bound.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Goal {
    pub objective: String,
    pub status: GoalStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<GoalAction>,
}

/// Where the agent's goal is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalStatus {
    Active,
    Paused,
    Blocked,
    Limited,
    Complete,
}

impl GoalStatus {
    /// Its name in the dump and the goal's line.
    pub fn name(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Blocked => "blocked",
            Self::Limited => "limited",
            Self::Complete => "complete",
        }
    }
}

/// What a client can ask of the goal, when the agent advertised it. Setting
/// a goal is a prompt (`/goal`), so it isn't one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalAction {
    Pause,
    Resume,
    Clear,
}

impl GoalAction {
    /// Every action, in the order they are offered.
    pub const ALL: [Self; 3] = [Self::Pause, Self::Resume, Self::Clear];

    /// Its name on the wire, AIR's and Brindle's both.
    pub fn name(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Resume => "resume",
            Self::Clear => "clear",
        }
    }

    /// The action named so, if one is.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|action| action.name() == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Task 1.3: a thread's number round-trips through the optional
    /// `thread` a message carries, and the last number stays put.
    #[test]
    fn a_thread_round_trips_through_its_optional_number() {
        assert_eq!(Thread::of(None), Thread::Main);
        assert_eq!(Thread::of(Some(ThreadId(3))), Thread::Child(ThreadId(3)));
        assert_eq!(Thread::Main.child(), None);
        assert_eq!(Thread::Child(ThreadId(3)).child(), Some(ThreadId(3)));
        assert_eq!(ThreadId::FIRST.next(), ThreadId(2));
        assert_eq!(ThreadId(u32::MAX).next(), ThreadId(u32::MAX));
        assert_eq!(ThreadId(7).to_string(), "7");
    }

    /// Task 1.3: running and blocked subagents, and running and paused
    /// tasks, are live; every end isn't.
    #[test]
    fn live_states_are_running_blocked_or_paused() {
        assert!(ChildState::Running.is_live());
        assert!(ChildState::Blocked.is_live());
        assert!(!ChildState::Ended { end: ChildEnd::Completed }.is_live());
        let live: Vec<TaskState> = [
            TaskState::Running,
            TaskState::Paused,
            TaskState::Completed,
            TaskState::Failed,
            TaskState::Stopped,
            TaskState::Lost,
        ]
        .into_iter()
        .filter(|state| state.is_live())
        .collect();
        assert_eq!(live, [TaskState::Running, TaskState::Paused]);
        assert_eq!(TaskState::Lost.name(), "lost");
    }

    /// Task 1.3: names for the dump and the menu, an unknown kind by its
    /// own, and each goal action by its wire name.
    #[test]
    fn kinds_statuses_and_actions_have_their_names() {
        assert_eq!(TaskKind::Shell.name(), "shell");
        assert_eq!(TaskKind::Other { name: "cron".into() }.name(), "cron");
        assert_eq!(GoalStatus::Limited.name(), "limited");
        for action in GoalAction::ALL {
            assert_eq!(GoalAction::named(action.name()), Some(action));
        }
        assert_eq!(GoalAction::named("set"), None);
    }
}
