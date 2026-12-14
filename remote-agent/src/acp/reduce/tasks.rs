//! Background tasks (OpenSpec change `agents-air-background-work`,
//! decision 7): AIR's `async_task_spawned`, `async_task_progress` and
//! `async_task_state_update` upsert a task in the main transcript's
//! session state (`Event::Task`), on whichever conversation they came, the
//! task's thread naming a subagent's. Each is bounded here, and at most
//! [`MAX_TASKS`] are kept: past it the task that ended first is removed
//! (`Event::TaskRemoved`), and when none has ended the new one is dropped
//! with a notice. A running task of the agent's own turn (`kind: turn`)
//! drives the agent's turn. Pure, as the rest of the reducer.

use brindle_transcript::{
    BackgroundTask, Event, MAX_PATH, NoticeLevel, NoticeWeight, TaskKind, TaskState, Thread, clean,
};

use crate::acp::forms::{Activity, ProgressForm, TaskForm};
use crate::acp::limits::{MAX_OTHER_NAME, MAX_TASK_ID, MAX_TASK_NAME, MAX_TASK_TEXT, MAX_TASKS};

use super::Step;
use super::text::{bound, cut_at};

/// A task's text as kept: cleaned and cut at `limit` bytes at a character
/// boundary.
fn field(text: &str, limit: usize) -> String {
    cut_at(clean(text), limit).0
}

/// A task's kind as kept: an unknown one's name cut at [`MAX_OTHER_NAME`].
pub(super) fn bounded_kind(kind: TaskKind) -> TaskKind {
    match kind {
        TaskKind::Other { name } => TaskKind::Other {
            name: field(&name, MAX_OTHER_NAME),
        },
        kind @ (TaskKind::Shell | TaskKind::Workflow | TaskKind::Monitor | TaskKind::Task | TaskKind::Turn) => kind,
    }
}

/// Whether a task id is kept: within [`MAX_TASK_ID`] and with no control
/// character, since a stop names the task by it and a cut id would name
/// another (decision 7).
pub(super) fn usable_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_TASK_ID && !id.chars().any(char::is_control)
}

/// The order tasks ended in, oldest first: the task a new one's room is
/// made from is the first of it still held. At most [`MAX_TASKS`] ids, as
/// only held tasks are in it.
pub(super) fn first_ended<'a>(ends: &'a [String], tasks: &[BackgroundTask]) -> Option<&'a str> {
    ends.iter()
        .map(String::as_str)
        .find(|id| tasks.iter().any(|task| task.id == *id && !task.state.is_live()))
}

impl Step<'_> {
    /// `async_task_spawned` on `thread`'s conversation: a new task, or a
    /// known one taken again whole and running.
    pub(super) fn task_spawned(&mut self, thread: Thread, form: TaskForm) {
        if !usable_id(&form.id) {
            return;
        }
        let call = form.call.as_deref().and_then(|call| self.tool(thread, &bound(clean(call))));
        let held = self.s.transcript.tasks().iter().find(|task| task.id == form.id).cloned();
        let task = BackgroundTask {
            id: form.id,
            thread: thread.child(),
            name: field(&form.name, MAX_TASK_NAME),
            kind: bounded_kind(form.kind),
            description: form.description.map(|text| field(&text, MAX_TASK_TEXT)),
            summary: None,
            output: form.output.map(|path| field(&path, MAX_PATH)),
            call: call.or_else(|| held.as_ref().and_then(|held| held.call)),
            state: TaskState::Running,
            stoppable: form.stoppable,
        };
        if held.is_none() && !self.room_for_a_task() {
            self.notice(
                NoticeLevel::Warning, NoticeWeight::Normal,
                format!(
                    "the agent runs more than {MAX_TASKS} background tasks, so \"{}\" isn't shown",
                    task.name
                ),
            );
            return;
        }
        self.set_task(task);
    }

    /// `async_task_progress`: the fields it carries change; a tool call id
    /// arriving late links the task. One for a task not held is dropped.
    pub(super) fn task_progress(&mut self, form: ProgressForm) {
        let Some(held) = self.s.transcript.tasks().iter().find(|task| task.id == form.id).cloned() else {
            return;
        };
        let thread = Thread::of(held.thread);
        let call = held
            .call
            .or_else(|| form.call.as_deref().and_then(|call| self.tool(thread, &bound(clean(call)))));
        let task = BackgroundTask {
            description: form.description.map(|text| field(&text, MAX_TASK_TEXT)).or(held.description.clone()),
            summary: form.summary.map(|text| field(&text, MAX_TASK_TEXT)).or(held.summary.clone()),
            output: form.output.map(|path| field(&path, MAX_PATH)).or(held.output.clone()),
            call,
            ..held
        };
        self.set_task(task);
    }

    /// `async_task_state_update`: the task's state and, when sent, its
    /// summary. One for a task not held is dropped.
    pub(super) fn task_state(&mut self, id: &str, state: TaskState, summary: Option<String>) {
        let Some(held) = self.s.transcript.tasks().iter().find(|task| task.id == id).cloned() else {
            return;
        };
        let task = BackgroundTask {
            state,
            summary: summary.map(|text| field(&text, MAX_TASK_TEXT)).or(held.summary.clone()),
            ..held
        };
        self.set_task(task);
    }

    /// Every task still running or paused is `Lost`: the agent stopped and
    /// can no longer say (decision 7).
    pub(super) fn lose_tasks(&mut self) {
        let live: Vec<BackgroundTask> =
            self.s.transcript.tasks().iter().filter(|task| task.state.is_live()).cloned().collect();
        // Not through `set_task`: the agent's own turn ends with its
        // process (`end_agent_turn`), and nothing waiting is sent to it.
        for task in live {
            self.s.task_ends.retain(|id| *id != task.id);
            self.s.task_ends.push(task.id.clone());
            self.emit(Event::Task {
                task: BackgroundTask {
                    state: TaskState::Lost,
                    ..task
                },
            });
        }
    }

    /// Whether a new task may be kept: there is room under [`MAX_TASKS`],
    /// or the task that ended first is removed for it.
    fn room_for_a_task(&mut self) -> bool {
        if self.s.transcript.tasks().len() < MAX_TASKS {
            return true;
        }
        let Some(first) = first_ended(&self.s.task_ends, self.s.transcript.tasks()).map(str::to_owned) else {
            return false;
        };
        self.s.task_ends.retain(|id| *id != first);
        self.emit(Event::TaskRemoved { id: first });
        true
    }

    /// Sets task `task`, emitting it only when it differs from the one
    /// held; keeps the order of ends, and a turn task drives the agent's
    /// turn (decision 7).
    fn set_task(&mut self, task: BackgroundTask) {
        let held = self.s.transcript.tasks().iter().find(|held| held.id == task.id);
        if held == Some(&task) {
            return;
        }
        let was_live = held.is_some_and(|held| held.state.is_live());
        let live = task.state.is_live();
        let turn = task.kind == TaskKind::Turn;
        self.s.task_ends.retain(|id| *id != task.id);
        if !live {
            self.s.task_ends.push(task.id.clone());
        }
        self.emit(Event::Task { task });
        if turn && live != was_live {
            self.activity(if live { Activity::Active } else { Activity::Inactive });
        }
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{Value, json};
    use brindle_transcript::{AgentTurn, Entry, ThreadId, TurnState};

    use super::super::harness::*;
    use super::*;

    fn on(session: &str, update: Value) -> String {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}})
            .to_string()
    }

    fn spawned(id: &str, kind: &str, call: Option<&str>) -> Value {
        let mut update = json!({"sessionUpdate": "async_task_spawned", "asyncTaskId": id, "name": format!("task {id}"),
            "taskType": kind, "canStop": true});
        if let Some(call) = call {
            update["toolCallId"] = json!(call);
        }
        update
    }

    fn state(id: &str, state: &str) -> Value {
        json!({"sessionUpdate": "async_task_state_update", "asyncTaskId": id, "state": state})
    }

    fn task(agent: &Agent, id: &str) -> BackgroundTask {
        agent.s.transcript.tasks().iter().find(|task| task.id == id).cloned().expect("a task")
    }

    #[test]
    fn a_tasks_kind_and_id_are_bounded() {
        assert_eq!(bounded_kind(TaskKind::Other { name: "k".repeat(100) }), TaskKind::Other { name: "k".repeat(64) });
        assert_eq!(bounded_kind(TaskKind::Shell), TaskKind::Shell);
        assert!(usable_id("bdcfrq5ky"));
        assert!(!usable_id(""));
        assert!(!usable_id(&"i".repeat(MAX_TASK_ID + 1)));
        assert!(!usable_id("a\nb"));
    }

    #[test]
    fn the_first_ended_task_is_the_first_of_the_ends_still_held_and_ended() {
        let task = |id: &str, state| BackgroundTask {
            id: id.into(),
            thread: None,
            name: id.into(),
            kind: TaskKind::Shell,
            description: None,
            summary: None,
            output: None,
            call: None,
            state,
            stoppable: false,
        };
        let tasks = [task("a", TaskState::Running), task("b", TaskState::Completed), task("c", TaskState::Failed)];
        let ends = ["gone".to_owned(), "c".to_owned(), "b".to_owned()];
        assert_eq!(first_ended(&ends, &tasks), Some("c"));
        assert_eq!(first_ended(&[], &tasks), None);
    }

    #[test]
    fn a_task_is_upserted_by_its_three_updates_and_linked_by_a_late_call_id() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&tool_call("call_1", "Run", "in_progress"));
        agent.feed(&update(spawned("b1", "shell", None)));
        assert_eq!(task(&agent, "b1").call, None);
        agent.feed(&update(json!({"sessionUpdate": "async_task_progress", "asyncTaskId": "b1",
            "toolCallId": "call_1", "outputFilePath": "/tmp/b1.out", "description": "Counting"})));
        let held = task(&agent, "b1");
        assert_eq!(held.call, agent.s.process.book.tools.get("call_1").copied());
        assert_eq!((held.output.as_deref(), held.description.as_deref()), (Some("/tmp/b1.out"), Some("Counting")));
        agent.feed(&update(json!({"sessionUpdate": "async_task_state_update", "asyncTaskId": "b1",
            "state": "completed", "summary": "Done"})));
        let held = task(&agent, "b1");
        assert_eq!((held.state, held.summary.as_deref()), (TaskState::Completed, Some("Done")));
        // Unknown ids change nothing.
        let out = agent.feed(&update(state("nope", "failed")));
        assert!(out.events.is_empty());
    }

    #[test]
    fn a_backgrounded_marker_sets_the_call_once() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&tool_call("call_1", "Run", "in_progress"));
        let marked = json!({"sessionUpdate": "tool_call_update", "toolCallId": "call_1",
            "_meta": {"jetbrains": {"air": {"asyncTasks": {"backgrounded": true}}}}});
        agent.feed(&update(marked.clone()));
        assert!(matches!(agent.last_entry().1, Entry::Tool { backgrounded: true, .. }));
        let out = agent.feed(&update(marked));
        assert!(out.events.is_empty(), "set once");
    }

    #[test]
    fn past_32_tasks_the_first_ended_goes_and_with_none_ended_the_new_one_is_dropped() {
        let mut agent = Agent::ready();
        agent.turn("go");
        for n in 0..MAX_TASKS {
            agent.feed(&update(spawned(&format!("t{n}"), "shell", None)));
        }
        agent.feed(&update(state("t5", "completed")));
        agent.feed(&update(state("t2", "failed")));
        agent.feed(&update(spawned("new", "shell", None)));
        let ids: Vec<&str> = agent.s.transcript.tasks().iter().map(|task| task.id.as_str()).collect();
        assert!(!ids.contains(&"t5") && ids.contains(&"t2") && ids.contains(&"new"), "{ids:?}");
        agent.feed(&update(spawned("newer", "shell", None)));
        agent.feed(&update(spawned("newest", "shell", None)));
        let ids: Vec<&str> = agent.s.transcript.tasks().iter().map(|task| task.id.as_str()).collect();
        assert_eq!(ids.len(), MAX_TASKS);
        assert!(!ids.contains(&"t2") && ids.contains(&"newer") && !ids.contains(&"newest"), "{ids:?}");
        assert!(agent.notices().iter().any(|n| n.contains("\"task newest\" isn't shown")));
    }

    #[test]
    fn a_subagents_task_names_its_thread() {
        let mut agent = Agent::ready();
        agent.turn("go");
        agent.feed(&on("s1", json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": "c1",
            "name": "Worker", "task": "t"})));
        agent.feed(&on("c1", spawned("b1", "shell", None)));
        assert_eq!(task(&agent, "b1").thread, Some(ThreadId(1)));
    }

    #[test]
    fn a_running_turn_task_drives_the_agents_own_turn() {
        let mut agent = Agent::ready();
        let id = agent.turn("go");
        agent.end(id, "end_turn");
        agent.feed(&update(spawned("turn1", "turn", None)));
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Running);
        agent.feed(&update(state("turn1", "completed")));
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Idle);
        assert!(matches!(agent.turn_state(), TurnState::Ended { .. }));
    }
}
