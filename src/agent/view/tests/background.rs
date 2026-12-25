//! Subagents, background tasks and the goal in the zone, in a GPUI test
//! window (OpenSpec change `agents-air-background-work`, tasks 6.2, 6.5
//! and 6.6).

use super::*;
use crate::actions::{AgentBackToMain, AgentClearGoal, AgentNextSubagent, AgentPauseGoal};
use crate::agent::model::Shown;
use crate::agent::test_support::agent;
use crate::agent::transcript::{
    BackgroundTask, Child, ChildEnd, ChildState, Goal, GoalAction, GoalStatus, TaskKind, TaskState, ThreadId, ToolHint, ToolKind,
    ToolStatus,
};

pub(super) fn child(thread: u32, call: Option<u64>, state: ChildState) -> Event {
    Event::Child {
        child: Child {
            thread: ThreadId(thread),
            parent: None,
            name: format!("explorer {thread}"),
            task: "Look around".into(),
            call: call.map(EntryId),
            state,
        },
    }
}

/// A subagent named `name`, linked to no call.
pub(super) fn child_named(thread: u32, name: &str, state: ChildState) -> Event {
    Event::Child {
        child: Child { thread: ThreadId(thread), parent: None, name: name.into(), task: "Look around".into(), call: None, state },
    }
}

pub(super) fn task(id: &str, call: Option<u64>, state: TaskState) -> BackgroundTask {
    BackgroundTask {
        id: id.into(),
        thread: None,
        name: format!("task {id}"),
        kind: TaskKind::Shell,
        description: Some("cargo watch".into()),
        summary: None,
        output: None,
        call: call.map(EntryId),
        state,
        stoppable: true,
    }
}

fn goal(status: GoalStatus) -> Goal {
    Goal {
        objective: "ship it".into(),
        status,
        tokens: Some(6149),
        budget: None,
        seconds: Some(17),
        actions: vec![GoalAction::Pause, GoalAction::Resume, GoalAction::Clear],
    }
}

fn call(id: &str, title: &str, status: ToolStatus) -> Entry {
    Entry::tool(id.into(), title.into(), ToolKind::Other, status)
}

impl Fixture {
    fn model_shown(&mut self) -> Shown {
        self.view.read_with(self.cx, |view, cx| view.agent.read(cx).model().shown())
    }

    fn conversation_handle(&mut self) -> FocusHandle {
        self.view.read_with(self.cx, |view, _| view.conversation_handle().clone())
    }

    /// The scrollers' item counts: the main one's, then the subagent's.
    fn scroller_items(&mut self) -> (usize, usize) {
        self.view.read_with(self.cx, |view, cx| (view.scroller.read(cx).item_count(), view.subagent_scroller().read(cx).item_count()))
    }

    /// The window's accessibility tree as text, active from now on.
    fn outline(&mut self) -> String {
        crate::test_support::a11y::activate(self.cx);
        crate::test_support::a11y::A11yTree::read(self.cx).outline()
    }

    /// The name of the first `--- hit` line starting `prefix`.
    fn hit_starting(&mut self, prefix: &str) -> String {
        let names = self.hit_names();
        names.iter().find(|name| name.starts_with(prefix)).cloned().unwrap_or_else(|| panic!("no {prefix}…: {names:?}"))
    }
}

/// 6.2 (decisions 6 and 13): a subagent's line opens its conversation,
/// which the subagent's own scroller draws, the prompt input hidden and
/// focus on the conversation; Back to Main Conversation shows main again,
/// whose scroller kept its items and place, the input and its focus back.
#[test]
fn a_subagents_line_opens_its_conversation_and_back_keeps_the_main_one() {
    let mut f = Fixture::new();
    f.feed(&[
        ready(),
        added(1, user("go")),
        added(2, call("call_a", "Agent: explore", ToolStatus::Completed)),
        added(3, agent("Started a subagent.")),
        child(1, Some(2), ChildState::Running),
    ]);
    f.calls();
    let main_top = f.view.read_with(f.cx, |view, cx| view.scroller.read(cx).scroll_top());
    let line = f.hit_starting("tool:");
    f.press(&line);
    assert_eq!(f.calls(), [Call::Watch(Some(1))]);
    assert_eq!(f.model_shown(), Shown::Child(ThreadId(1)));
    let watch = f.zone.last_request();
    f.zone.sink.thread_page(watch, ThreadId(1), vec![added(1, agent("from the subagent")).to_value()], Some(false)).unwrap();
    f.zone.sink.reply(watch, Ok(()));
    f.settle();
    f.cx.run_until_parked();
    // Its entry and its working row, since it runs.
    assert_eq!(f.scroller_items().1, 2, "the subagent's entry in its own scroller");
    let working = f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().working_row_of(Which::Subagent));
    assert!(working.is_some(), "a running subagent works");
    assert!(f.cx.debug_bounds("agent-subagent-conversation").is_some(), "the subagent's conversation is drawn");
    assert!(f.cx.debug_bounds("agent-prompt-drop").is_none(), "no prompt input while a subagent shows");
    let conversation = f.conversation_handle();
    assert_eq!(f.focused(), Some(conversation), "focus on the conversation");
    let outline = f.outline();
    assert!(outline.contains(&format!("Log \"{SUBAGENT_CONVERSATION}\"")), "{outline}");

    f.cx.dispatch_action(AgentBackToMain);
    f.settle();
    f.cx.run_until_parked();
    assert_eq!(f.calls(), [Call::Watch(None)]);
    assert_eq!(f.model_shown(), Shown::Main);
    assert!(f.cx.debug_bounds("agent-prompt-drop").is_some(), "the input is back");
    assert!(f.cx.debug_bounds("agent-subagent-conversation").is_none());
    let prompt = f.prompt_handle();
    assert_eq!(f.focused(), Some(prompt), "focus back in the input");
    let (main, _) = f.scroller_items();
    assert_eq!(main, f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().item_count()), "main kept its items");
    assert_eq!(f.view.read_with(f.cx, |view, cx| view.scroller.read(cx).scroll_top()), main_top, "and its place");

    // Opened again, the subagent's scroller starts over at its end.
    f.cx.dispatch_action(AgentNextSubagent);
    f.settle();
    assert_eq!(f.calls(), [Call::Watch(Some(1))]);
    assert_eq!(f.scroller_items().1, 0, "nothing until its page comes");
}

/// 6.2 (decision 6): a subagent's line draws as the subagent: lucide
/// `bot`, `running` while the subagent runs whatever the call says, its
/// state's word once it waits.
#[test]
fn a_subagents_line_follows_the_subagent() {
    let mut f = Fixture::new();
    f.feed(&[
        ready(),
        added(1, user("go")),
        added(2, call("call_a", "Agent: explore", ToolStatus::Completed)),
        child(1, Some(2), ChildState::Running),
    ]);
    let line = |f: &mut Fixture| {
        f.view.read_with(f.cx, |view, cx| {
            view.agent.read(cx).model().tool_line(Which::Main, EntryId(2), (ToolStatus::Completed, false, false))
        })
    };
    let ToolLine::Subagent(running) = line(&mut f) else { panic!("not a subagent's line") };
    assert_eq!(
        (running.thread, running.status, running.description.as_deref()),
        (ThreadId(1), TraceStatus::Running, Some("running"))
    );
    f.hit_starting("tool:2");
    f.feed(&[child(1, Some(2), ChildState::Blocked)]);
    let ToolLine::Subagent(waits) = line(&mut f) else { panic!("not a subagent's line") };
    assert_eq!(waits.description.as_deref(), Some("waiting for approval"));
}

/// A subagent's record naming `name`, sent `task`, started by no call.
fn lister(thread: u32, task: &str, state: ChildState) -> Event {
    Event::Child {
        child: Child { thread: ThreadId(thread), parent: None, name: "lister".into(), task: task.into(), call: None, state },
    }
}

/// A SendMessage call that sent subagent `thread` the message `text`.
fn sending(thread: u32, text: &str) -> Entry {
    let mut entry = call("c1", "SendMessage", ToolStatus::Completed);
    if let Entry::Tool { hint, .. } = &mut entry {
        *hint = Some(ToolHint::Message { thread: ThreadId(thread), text: text.into() });
    }
    entry
}

/// `agents-subagent-spawn-line` 4.1 (decisions 5 and 7): an unlinked
/// subagent's start is a line with its task, and a press on the line, or on
/// its task, shows the subagent's conversation with focus on it, also once
/// the subagent ended.
#[test]
fn a_subagents_start_line_shows_its_task_and_opens_its_conversation() {
    let mut f = Fixture::new();
    f.feed(&[
        ready(),
        added(1, user("go")),
        lister(1, "List files in directory", ChildState::Running),
        added(2, Entry::Subagent { thread: ThreadId(1) }),
    ]);
    f.calls();
    assert!(f.hit_names().iter().any(|name| name == "subagent:2"), "{:?}", f.hit_names());
    assert!(f.cx.debug_bounds("agent-subagent-task").is_some(), "the task is the line's second line");
    // One button, the task its description (no second control).
    f.outline();
    let tree = crate::test_support::a11y::A11yTree::read(f.cx);
    let line = tree.find(brindle_ui::a11y::Role::Button, "lister");
    // The state's word first (review N12, decision 5), then the task.
    assert_eq!(line.description.as_deref(), Some("running. List files in directory"));
    assert!(tree.try_find(brindle_ui::a11y::Role::Button, "List files in directory").is_none(), "no second button");
    f.press("subagent:2");
    f.cx.run_until_parked();
    assert_eq!(f.calls(), [Call::Watch(Some(1))]);
    assert_eq!(f.model_shown(), Shown::Child(ThreadId(1)));
    let conversation = f.conversation_handle();
    assert_eq!(f.focused(), Some(conversation), "focus on the conversation");

    // Back, and a press on the task's own text opens it as the line does.
    f.cx.dispatch_action(AgentBackToMain);
    f.settle();
    f.calls();
    // Its text starts at the row's left; the row itself runs on past it.
    let row = f.cx.debug_bounds("agent-subagent-task").expect("the task is drawn");
    let task = gpui::point(row.origin.x + gpui::px(12.), row.center().y);
    f.cx.simulate_mouse_move(task, None, Modifiers::none());
    f.cx.simulate_mouse_down(task, gpui::MouseButton::Left, Modifiers::none());
    f.cx.simulate_mouse_up(task, gpui::MouseButton::Left, Modifiers::none());
    f.settle();
    f.cx.run_until_parked();
    assert_eq!(f.model_shown(), Shown::Child(ThreadId(1)), "a press on the task's text shows the subagent");
    // Back, and the subagent ended: the line still opens it.
    f.cx.dispatch_action(AgentBackToMain);
    f.settle();
    f.calls();
    f.feed(&[lister(1, "List files in directory", ChildState::Ended { end: ChildEnd::Completed })]);
    f.press("subagent:2");
    f.cx.run_until_parked();
    assert_eq!(f.model_shown(), Shown::Child(ThreadId(1)));
}

/// Review S2 (`agents-subagent-spawn-line`, "Motion only while an agent
/// works"): a group a running subagent holds live keeps the clock after the
/// turn ended, a subagent that waits for approval too (its group's spinner
/// is drawn), and it stops when the subagent ends; in a shown subagent's
/// conversation the main list's group wants none.
#[test]
fn a_running_subagents_group_keeps_the_motion_clock_after_the_turn() {
    let mut f = Fixture::new();
    let running = |f: &mut Fixture| f.cx.update(|_, cx| Motion::running(cx));
    f.feed(&[ready(), added(1, user("go")), working()]);
    f.feed(&[lister(1, "List files", ChildState::Running), added(2, Entry::Subagent { thread: ThreadId(1) })]);
    f.feed(&[added(3, agent("Started it.")), Event::Turn { state: TurnState::Ended { stop: crate::agent::transcript::StopReason::EndTurn } }]);
    assert!(running(&mut f), "the subagent runs: the group's spinner and the line's shimmer move");
    f.feed(&[lister(1, "List files", ChildState::Blocked)]);
    assert!(running(&mut f), "waiting for approval: the group still spins");
    f.feed(&[lister(1, "List files", ChildState::Ended { end: ChildEnd::Completed })]);
    assert!(!running(&mut f), "ended: nothing moves");
}

/// Review S5: a subagent holds its group live, and the clock running, only
/// while the session can still report on it. Lost, broken, or exited, the
/// group reads as ended and nothing moves; the shown subagent's own
/// conversation stops working the same way.
#[test]
fn a_subagents_group_is_over_and_the_clock_stops_once_the_session_is_gone() {
    type End = fn(&mut Fixture);
    let ends: [(&str, End); 3] = [
        ("lost", |f| f.zone.sink.lost("gone")),
        ("broken", |f| f.zone.sink.broken("why")),
        ("exited", |f| f.zone.sink.exited(Some(3))),
    ];
    for (name, end) in ends {
        let mut f = Fixture::new();
        let running = |f: &mut Fixture| f.cx.update(|_, cx| Motion::running(cx));
        f.feed(&[ready(), added(1, user("go")), working()]);
        f.feed(&[lister(1, "List files", ChildState::Running), added(2, Entry::Subagent { thread: ThreadId(1) })]);
        f.feed(&[added(3, agent("Started it.")), Event::Turn { state: TurnState::Ended { stop: crate::agent::transcript::StopReason::EndTurn } }]);
        assert!(running(&mut f), "{name}: the subagent runs");
        end(&mut f);
        f.settle();
        let titles = f.view.read_with(f.cx, |view, cx| {
            view.agent.read(cx).model().step_groups().map(|(_, _, title)| title.to_string()).collect::<Vec<_>>()
        });
        assert!(titles.is_empty(), "{name}: a finished run of one is bare, so no group is live: {titles:?}");
        assert!(!running(&mut f), "{name}: nothing moves");
    }
}

/// Review S5: a respawned session that finds the subagent still running
/// holds its group live again, and the clock runs.
#[test]
fn a_subagents_group_goes_live_again_when_the_session_comes_back() {
    let mut f = Fixture::new();
    let running = |f: &mut Fixture| f.cx.update(|_, cx| Motion::running(cx));
    let titles = |f: &mut Fixture| {
        f.view.read_with(f.cx, |view, cx| {
            view.agent.read(cx).model().step_groups().map(|(_, _, title)| title.to_string()).collect::<Vec<_>>()
        })
    };
    f.feed(&[ready(), added(1, user("go")), working()]);
    f.feed(&[lister(1, "List files", ChildState::Running), added(2, Entry::Subagent { thread: ThreadId(1) })]);
    f.feed(&[added(3, agent("Started it.")), Event::Turn { state: TurnState::Ended { stop: crate::agent::transcript::StopReason::EndTurn } }]);
    f.zone.sink.lost("gone");
    f.settle();
    assert!(!running(&mut f), "nothing moves while lost");
    f.zone.agent.update(f.cx, |agent, cx| {
        let absorbed = agent.model.respawning();
        agent.apply_absorbed(absorbed, cx);
    });
    f.feed(&[ready(), lister(1, "List files", ChildState::Running)]);
    f.settle();
    assert_eq!(titles(&mut f), ["Working…"], "the group is live again");
    assert!(running(&mut f), "and moves");
}

/// Review S5: a shown subagent's own conversation stops working once the
/// session is gone.
#[test]
fn a_shown_subagents_working_row_ends_when_the_session_is_lost() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), lister(1, "List files", ChildState::Running), added(2, Entry::Subagent { thread: ThreadId(1) })]);
    f.zone.agent.update(f.cx, |agent, cx| agent.show(Shown::Child(ThreadId(1)), cx));
    f.settle();
    let working = |f: &mut Fixture| f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().working_row_of(Which::Subagent));
    assert!(working(&mut f).is_some(), "the subagent works");
    f.zone.sink.lost("gone");
    f.settle();
    assert!(working(&mut f).is_none(), "no row once lost");
}

/// A subagent sent no task has no second line; one that waits says so.
#[test]
fn a_start_line_with_no_task_has_no_second_line_and_says_when_it_waits() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), lister(1, "", ChildState::Blocked), added(2, Entry::Subagent { thread: ThreadId(1) })]);
    assert!(f.hit_names().iter().any(|name| name == "subagent:2"));
    assert!(f.cx.debug_bounds("agent-subagent-task").is_none(), "no task, no second line");
    f.outline();
    let tree = crate::test_support::a11y::A11yTree::read(f.cx);
    let line = tree.find(brindle_ui::a11y::Role::Button, "lister");
    assert_eq!(line.description.as_deref(), Some("waiting for approval"));
}

/// A subagent a call started shows the call's line alone.
#[test]
fn a_linked_subagent_shows_the_calls_line_and_no_start_line() {
    let mut f = Fixture::new();
    f.feed(&[
        ready(),
        added(1, user("go")),
        added(2, call("call_a", "Agent: explore", ToolStatus::Completed)),
        child(1, Some(2), ChildState::Running),
        added(3, Entry::Subagent { thread: ThreadId(1) }),
    ]);
    let names = f.hit_names();
    assert!(names.iter().any(|name| name == "tool:2"), "{names:?}");
    assert!(!names.iter().any(|name| name.starts_with("subagent:")), "{names:?}");
}

/// A resume draws a Messaged line at its place with its own task, which a
/// press follows to the subagent.
#[test]
fn a_resume_draws_a_messaged_line_that_opens_the_subagent() {
    let mut f = Fixture::new();
    f.feed(&[
        ready(),
        added(1, user("go")),
        lister(1, "List files", ChildState::Ended { end: ChildEnd::Completed }),
        added(2, Entry::SubagentMessage { thread: ThreadId(1), task: Some("Now count them".into()) }),
        added(3, agent("Resumed it.")),
    ]);
    f.calls();
    assert!(f.hit_names().iter().any(|name| name == "subagent-message:2"), "{:?}", f.hit_names());
    assert!(f.cx.debug_bounds("agent-subagent-task").is_some());
    f.outline();
    let tree = crate::test_support::a11y::A11yTree::read(f.cx);
    let line = tree.find(brindle_ui::a11y::Role::Button, "Messaged lister");
    assert_eq!(line.description.as_deref(), Some("Now count them"));
    f.press("subagent-message:2");
    f.cx.run_until_parked();
    assert_eq!(f.calls(), [Call::Watch(Some(1))]);
    assert_eq!(f.model_shown(), Shown::Child(ThreadId(1)));
}

/// A SendMessage call that says whom it messaged draws the line in its row,
/// with no tool line and no resume, and a press on the row shows the
/// subagent (`agents-messaged-line-from-call`).
#[test]
fn a_send_message_row_is_the_messaged_line() {
    let mut f = Fixture::new();
    f.feed(&[
        ready(),
        added(1, user("go")),
        lister(1, "List files", ChildState::Ended { end: ChildEnd::Completed }),
        added(2, sending(1, "Now count them")),
        added(3, agent("Sent it.")),
    ]);
    f.calls();
    let names = f.hit_names();
    assert!(names.iter().any(|name| name == "tool:2"), "the call's row keeps its name: {names:?}");
    assert!(!names.iter().any(|name| name.starts_with("subagent-message:")), "no second line: {names:?}");
    let outline = f.outline();
    assert!(outline.contains("Messaged lister") &&!outline.contains("SendMessage"), "{outline}");
    f.press("tool:2");
    f.cx.run_until_parked();
    assert_eq!(f.calls(), [Call::Watch(Some(1))]);
    assert_eq!(f.model_shown(), Shown::Child(ThreadId(1)));
    assert_eq!(f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().sheet()), ZoneSheet::Closed, "no sheet opened");
}

/// 6.2 (decision 7): a backgrounded call reads `in background` while its
/// task runs, and its end's word once the task fails.
#[test]
fn a_backgrounded_line_reads_its_tasks_state() {
    let mut f = Fixture::new();
    f.feed(&[
        ready(),
        added(1, user("go")),
        added(2, call("call_b", "Bash: cargo watch", ToolStatus::Completed)),
        Event::Task { task: task("t1", Some(2), TaskState::Running) },
    ]);
    let line = |f: &mut Fixture| {
        f.view.read_with(f.cx, |view, cx| {
            view.agent.read(cx).model().tool_line(Which::Main, EntryId(2), (ToolStatus::Completed, false, false))
        })
    };
    let ToolLine::Background(running) = line(&mut f) else { panic!("not a backgrounded line") };
    assert_eq!((running.status, running.description.as_deref()), (TraceStatus::Running, Some("in background")));
    f.hit_starting("tool:2");
    f.feed(&[Event::Task { task: task("t1", Some(2), TaskState::Failed) }]);
    let ToolLine::Background(failed) = line(&mut f) else { panic!("not a backgrounded line") };
    assert_eq!(failed.description.as_deref(), Some("failed"));
}

/// 6.2 (decision 7, the user's 2026-12-14 decision): a press on a
/// backgrounded line whose call has no output yet opens its task's sheet,
/// with Stop in the footer; its Stop sends `AGENT_STOP_TASK` for it.
#[test]
fn a_backgrounded_line_with_no_output_opens_its_tasks_sheet() {
    let mut f = Fixture::new();
    f.feed(&[
        ready(),
        added(1, user("go")),
        added(2, call("call_b", "Bash: cargo watch", ToolStatus::Completed)),
        Event::Task { task: task("t1", Some(2), TaskState::Running) },
    ]);
    f.calls();
    let line = f.hit_starting("tool:2");
    f.press(&line);
    f.cx.run_until_parked();
    let sheet = f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().sheet());
    assert_eq!(sheet, ZoneSheet::Task { id: "t1".into() });
    assert!(f.cx.debug_bounds("ui-sheet-footer").is_some(), "the footer holds Stop");
    f.press("sheet:stop");
    assert_eq!(f.calls(), [Call::StopTask("t1".into())]);
}

/// The words of a menu's entries: labels in brackets, a separator a dash.
fn menu_words(entries: &[MenuEntry]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| match entry {
            MenuEntry::Label(text) => format!("[{text}]"),
            MenuEntry::Item(item) => format!("{}{}", " ".repeat(item.indent), item.label),
            MenuEntry::Separator => "-".into(),
        })
        .collect()
}

/// `agents-breadcrumb-menus`, decisions 1 and 2: the line always has the
/// conversation button, a plain page until the session holds a subagent,
/// then a menu; the tasks button appears with the first task and says how
/// many run; each menu lists its rows, and choosing a subagent's shows it.
#[test]
fn the_line_has_a_conversation_menu_and_a_tasks_menu() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go"))]);
    assert!(f.cx.debug_bounds("agent-trail").is_some(), "the line is always there");
    assert!(f.cx.debug_bounds("agent-crumb-conversation").is_none(), "a page until there is a subagent");
    assert!(f.cx.debug_bounds("agent-crumb-tasks").is_none(), "no tasks button without a task");
    f.feed(&[child(1, None, ChildState::Running), Event::Task { task: task("t1", None, TaskState::Running) }]);
    f.cx.run_until_parked();
    let conversation = f.view.read_with(f.cx, |view, _| view.crumb_words.borrow().clone());
    assert_eq!(conversation.conversation.as_ref(), "Main conversation");
    assert_eq!(conversation.tasks.map(|(words, short)| (words.to_string(), short.to_string())), Some(("1 task".to_string(), "1".to_string())));
    let entries = f.view.read_with(f.cx, |view, cx| view.conversation_menu().read(cx).entries().to_vec());
    assert_eq!(menu_words(&entries), ["Main conversation", "[Subagents]", "explorer 1"]);
    let entries = f.view.read_with(f.cx, |view, cx| view.tasks_menu().read(cx).entries().to_vec());
    assert_eq!(menu_words(&entries), ["[Main conversation]", "task t1"]);

    f.calls();
    f.press("breadcrumb-conversation");
    f.press("breadcrumb-conversation-item:2");
    assert_eq!(f.calls(), [Call::Watch(Some(1))], "the subagent's row shows it");
    assert_eq!(f.model_shown(), Shown::Child(ThreadId(1)));
}

/// 6.2 (decision 10): a task's sheet lists its lines, and its footer's
/// Stop sends `AGENT_STOP_TASK` for it; a task the agent can't stop has no
/// Stop.
#[test]
fn a_tasks_sheet_stops_it_from_its_footer() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), Event::Task { task: task("t1", None, TaskState::Running) }]);
    f.calls();
    // The tasks menu's task row: its sheet, focus in it.
    f.press("breadcrumb-tasks");
    f.press("breadcrumb-tasks-item:1");
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("ui-sheet-footer").is_some(), "the footer holds Stop");
    let lines = f.view.read_with(f.cx, |view, cx| view.sheet_scroller.read(cx).item_count());
    assert_eq!(lines, 4, "its conversation, kind, state and description");
    // The sheet's stops: its close, then its Stop.
    let (stops, expected) = f.view.read_with(f.cx, |view, cx| {
        (view.stops(cx), vec![view.sheet_close.clone(), view.sheet_stop_handle().clone()])
    });
    assert_eq!(stops, expected);
    f.press("sheet:stop");
    assert_eq!(f.calls(), [Call::StopTask("t1".into())]);
    let (stop, close) = f.view.read_with(f.cx, |view, _| (view.sheet_stop_handle().clone(), view.sheet_close.clone()));
    assert_eq!(f.focused(), Some(stop), "the press focused Stop");

    // Once stopped, Stop goes, and focus that was on it stays in the sheet,
    // on its close (found by `agent-background-task-stop`).
    f.feed(&[Event::Task { task: task("t1", None, TaskState::Stopped) }]);
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("ui-sheet-footer").is_none(), "no Stop once stopped");
    assert_eq!(f.focused(), Some(close), "focus on the sheet's close");

    let unstoppable = BackgroundTask { stoppable: false, ..task("t1", None, TaskState::Running) };
    f.feed(&[Event::Task { task: unstoppable }]);
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("ui-sheet-footer").is_none(), "no Stop the agent wouldn't take");
}

/// 6.5 (G25, decision 12): the goal's line first in the plans area, its
/// title and status words, in each status; gone with the goal.
#[test]
fn the_goal_line_reads_each_status() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go"))]);
    assert!(f.cx.debug_bounds("agent-goal").is_none());
    for (status, word) in [
        (GoalStatus::Active, "active"),
        (GoalStatus::Paused, "paused"),
        (GoalStatus::Blocked, "blocked"),
        (GoalStatus::Limited, "limited"),
        (GoalStatus::Complete, "complete"),
    ] {
        f.feed(&[Event::Goal { goal: Some(goal(status)) }]);
        f.cx.run_until_parked();
        assert!(f.cx.debug_bounds("agent-goal").is_some(), "{status:?}: no goal line");
        let line = f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().goal().map(model::goal_line));
        let line = line.expect("a goal");
        assert_eq!(line.title, "Goal: ship it");
        assert_eq!(line.description, format!("{word} · 6149 tokens · 17s"));
        assert_eq!(line.running, status == GoalStatus::Active, "{status:?}");
        // Its plain line, first in the plans area: no plan's block
        // around it.
        assert!(f.cx.debug_bounds("agent-plans").is_some() && f.cx.debug_bounds("trace-line").is_some());
    }
    f.feed(&[Event::Goal { goal: None }]);
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("agent-goal").is_none(), "cleared, the line goes");
}

/// 6.3 (decision 12): Pause and Clear Agent Goal send `AGENT_GOAL` while
/// the goal takes them; Pause isn't sent while the goal is paused.
#[test]
fn the_goal_actions_send_the_goal_request() {
    let mut f = Fixture::new();
    f.feed(&[ready(), Event::Goal { goal: Some(goal(GoalStatus::Active)) }]);
    f.calls();
    f.cx.dispatch_action(AgentPauseGoal);
    f.settle();
    assert_eq!(f.calls(), [Call::Goal(GoalAction::Pause)]);
    f.feed(&[Event::Goal { goal: Some(goal(GoalStatus::Paused)) }]);
    f.cx.dispatch_action(AgentPauseGoal);
    f.settle();
    assert_eq!(f.calls(), [], "a paused goal takes no pause");
    f.cx.dispatch_action(AgentClearGoal);
    f.settle();
    assert_eq!(f.calls(), [Call::Goal(GoalAction::Clear)]);
}

/// Decision 13 (the user's, 2026-12-14): the predicted prompt (ghost text
/// in the input since `agents-prompt-ghost-text-send-now`), like the prompt
/// input, isn't drawn while a subagent's conversation shows, since a prompt
/// goes to the main conversation; back on main, it is drawn again.
#[test]
fn a_shown_subagent_hides_the_suggestion() {
    let mut f = Fixture::new();
    f.feed(&[
        ready(),
        added(1, user("go")),
        child(1, None, ChildState::Running),
        Event::Suggested { text: Some("Run the tests".into()) },
    ]);
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("prompt-ghost").is_some(), "the ghost text on main");
    f.zone.agent.update(f.cx, |agent, cx| agent.show(Shown::Child(ThreadId(1)), cx));
    f.settle();
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("agent-subagent-conversation").is_some());
    assert!(f.cx.debug_bounds("prompt-ghost").is_none(), "no ghost text while a subagent shows");
    f.zone.agent.update(f.cx, |agent, cx| agent.show(Shown::Main, cx));
    f.settle();
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("prompt-ghost").is_some(), "the ghost text back on main");
}

/// 6.6 (G26, decision 4 of `agents-breadcrumb-menus`): while a subagent
/// shows, the conversation button carries a destructive `waiting` badge
/// when the main conversation waits on a permission, and its accessible name
/// says so; none once it is answered.
#[test]
fn a_waiting_conversations_button_carries_a_badge() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), child(1, None, ChildState::Running)]);
    f.zone.agent.update(f.cx, |agent, cx| agent.show(Shown::Child(ThreadId(1)), cx));
    f.settle();
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("breadcrumb-item-0").is_some(), "the subagent's button");
    assert!(f.cx.debug_bounds("breadcrumb-badge-0").is_none(), "main doesn't wait");
    f.feed(&[Event::Turn { state: TurnState::Blocked }, added(2, permission())]);
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("breadcrumb-badge-0").is_some(), "main waits: the button has the badge");
    let outline = f.outline();
    assert!(outline.contains(&format!("explorer 1, {WAITING_BADGE} for approval")), "{outline}");
    f.feed(&[Event::Answered { id: EntryId(2), outcome: PermissionOutcome::Selected { option: "reject-once".into() } }]);
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("breadcrumb-badge-0").is_none(), "answered, no badge");
}

/// Main's entries 1 and 2 (a message and a call) and the shown subagent's
/// entries 1 and 2 (`sub`), which number from 1 as main's do: the
/// conversation shown after the subagent's page came.
fn subagent_shown(f: &mut Fixture, main: &str, sub: [&str; 2]) {
    f.feed(&[
        ready(),
        added(1, agent(main)),
        added(2, call("call_a", "Agent: explore", ToolStatus::Completed)),
        child(1, Some(2), ChildState::Running),
    ]);
    f.calls();
    let line = f.hit_starting("tool:");
    f.press(&line);
    let watch = f.zone.last_request();
    let page = vec![added(1, agent(sub[0])).to_value(), added(2, agent(sub[1])).to_value()];
    f.zone.sink.thread_page(watch, ThreadId(1), page, Some(false)).unwrap();
    f.zone.sink.reply(watch, Ok(()));
    f.settle();
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("agent-subagent-conversation").is_some(), "the subagent's conversation is drawn");
}

fn clipboard_text(f: &mut Fixture) -> Option<String> {
    f.cx.read_from_clipboard().and_then(|item| item.text())
}

/// A message's Copy button in a subagent's conversation copies that
/// conversation's entry, not main's entry of the same number.
#[test]
fn a_subagents_message_copies_its_own_text() {
    let mut f = Fixture::new();
    subagent_shown(&mut f, "main text", ["sub one", "sub two"]);
    f.press("copy-message:1");
    assert_eq!(clipboard_text(&mut f).as_deref(), Some("sub one"));
    f.press("copy-message:2");
    assert_eq!(clipboard_text(&mut f).as_deref(), Some("sub two"), "main has no entry 2 message");
}

/// The other copies a zone makes while a subagent shows, checked against a
/// main entry of the same number: a code block's button copies the code it
/// was drawn with, and a selection's Copy copies the shown conversation's.
#[test]
fn a_subagents_code_block_and_selection_copy_their_own_text() {
    let mut f = Fixture::new();
    subagent_shown(&mut f, "```\nmain code\n```\n", ["```\nsub code\n```\n", "Sub two words."]);
    f.press("copy-code:1.0.0");
    assert_eq!(clipboard_text(&mut f).as_deref(), Some("sub code\n"));
    let at = f.hit_or_panic("text:2.0.0");
    f.cx.simulate_mouse_move(at, None, Modifiers::none());
    f.cx.simulate_event(gpui::MouseDownEvent {
        button: gpui::MouseButton::Left,
        position: at,
        modifiers: Modifiers::none(),
        click_count: 3,
        first_mouse: false,
    });
    f.cx.simulate_mouse_up(at, gpui::MouseButton::Left, Modifiers::none());
    f.settle();
    f.cx.write_to_clipboard(ClipboardItem::new_string("before".into()));
    f.cx.dispatch_action(crate::actions::Copy);
    // A press past the line's end takes its last word: of the shown text.
    let copied = clipboard_text(&mut f).unwrap_or_default();
    assert!(!copied.is_empty() && copied != "before" && "Sub two words.".contains(&copied), "the shown conversation's selection: {copied:?}");
}

/// A table's buttons in a subagent's conversation copy that
/// conversation's table (OpenSpec change `agents-table-copy`), whatever
/// main's entry of the same number holds.
#[test]
fn a_subagents_table_copies_its_own_table() {
    let mut f = Fixture::new();
    subagent_shown(&mut f, "| MAIN |\n| - |\n| 1 |\n", ["| SUB |\n| - |\n| 2 |\n", "| SUB2 |\n| - |\n| 3 |\n"]);
    f.press("copy-table-md:1.0.0");
    assert_eq!(clipboard_text(&mut f).as_deref(), Some("| SUB |\n| --- |\n| 2 |\n"));
    f.press("copy-table-html:2.0.0");
    assert!(clipboard_text(&mut f).is_some_and(|html| html.contains("<th>SUB2</th>")), "a table main has no entry for");
}


/// A subagent's pending request: its title names the subagent, and the
/// request asks for one allow button (`agents-breadcrumb-menus`).
pub(super) fn ask_event(thread: u32, entry: u64, title: &str) -> Event {
    use crate::agent::transcript::Ask;
    Event::Asked(Box::new(Ask {
        thread: ThreadId(thread),
        entry: EntryId(entry),
        request: Entry::Permission {
            call: Some("call_x".into()),
            title: title.into(),
            description: None,
            asks: None,
            options: vec![
                PermissionOption { id: "reject-once".into(), name: "Reject".into(), kind: PermissionKind::RejectOnce, cut: false },
                PermissionOption { id: "allow-once".into(), name: "Allow once".into(), kind: PermissionKind::AllowOnce, cut: false },
            ],
            outcome: None,
        },
        call: None,
    }))
}

/// Decision 4: a subagent's request is a `Confirmation` at the end of the
/// main conversation, titled with the subagent, its buttons stops after the
/// main requests'; a press answers it naming its thread, and the request
/// going (answered, or cancelled) takes its row and stops with it.
#[test]
fn a_subagents_request_is_answered_from_the_main_conversation() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), child(1, None, ChildState::Running), child(2, None, ChildState::Running)]);
    f.feed(&[ask_event(1, 3, "npm test")]);
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("agent-ask").is_some(), "the request is drawn in the main conversation");
    let dump = f.view.read_with(f.cx, |view, cx| {
        view.agent.read(cx).model().ask_rows().iter().map(|row| format!("{:?}", row.block.body)).collect::<Vec<_>>().join("\n")
    });
    assert!(dump.contains("explorer 1 asks: npm test"), "{dump}");
    let (reject, allow) = f.view.read_with(f.cx, |view, _| {
        (view.ask_handle(ThreadId(1), EntryId(3), "reject-once").cloned(), view.ask_handle(ThreadId(1), EntryId(3), "allow-once").cloned())
    });
    let (reject, allow) = (reject.expect("a button"), allow.expect("a button"));
    let stops = f.view.read_with(f.cx, |view, cx| view.stops(cx));
    let at = stops.iter().position(|stop| *stop == reject).expect("a stop");
    assert_eq!(stops.get(at + 1), Some(&allow), "its buttons in order: {stops:?}");

    f.calls();
    f.rest();
    f.press("ask:1:3:allow-once");
    assert_eq!(f.calls(), [Call::AnswerIn(1, 3, Some("allow-once".into()))], "naming its thread, to the conversation that asked");
    f.feed(&[Event::AskSettled { thread: ThreadId(1), entry: EntryId(3) }]);
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("agent-ask").is_none(), "settled, it goes");
    assert!(f.view.read_with(f.cx, |view, _| view.ask_handle(ThreadId(1), EntryId(3), "allow-once").is_none()), "and its stops");
}

/// Two subagents' requests with one entry number are two rows with their
/// own buttons; answering one leaves the other, and focus on a button that
/// goes lands on the prompt, never on the other request's button.
#[test]
fn two_requests_keep_their_own_buttons_and_focus_goes_home() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), child(1, None, ChildState::Running), child(2, None, ChildState::Running)]);
    f.feed(&[ask_event(1, 3, "npm test"), ask_event(2, 3, "rm -r build")]);
    f.cx.run_until_parked();
    let first = f.view.read_with(f.cx, |view, _| view.ask_handle(ThreadId(1), EntryId(3), "allow-once").cloned()).expect("a button");
    f.focus(&first);
    assert_eq!(f.focused(), Some(first.clone()));
    f.calls();
    f.rest();
    f.press("ask:2:3:allow-once");
    assert_eq!(f.calls(), [Call::AnswerIn(2, 3, Some("allow-once".into()))], "the second's own");
    // The press focused the second's button; it goes with its request, and
    // focus goes to the prompt, not to the first request's button.
    let prompt = f.prompt_handle();
    f.feed(&[Event::AskSettled { thread: ThreadId(2), entry: EntryId(3) }]);
    f.cx.run_until_parked();
    assert_eq!(f.focused(), Some(prompt), "the answered request's button went: focus is home");
    f.focus(&first);
    assert_eq!(f.focused(), Some(first.clone()), "the first's is still a stop");
    f.feed(&[Event::AskSettled { thread: ThreadId(1), entry: EntryId(3) }]);
    f.cx.run_until_parked();
    let prompt = f.prompt_handle();
    assert_eq!(f.focused(), Some(prompt), "the button went: focus is on the prompt");
}

/// The line's stops (the spec's order): the conversation button, the tasks
/// button, then the git row's, after the prompt's controls, just before
/// focus goes round to the prompt; shift-tab from the prompt goes back
/// through them.
#[test]
fn the_lines_buttons_are_stops_before_the_git_row() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), child(1, None, ChildState::Running), Event::Task { task: task("t1", None, TaskState::Running) }]);
    f.cx.run_until_parked();
    let (conversation, tasks, stops) = f.view.read_with(f.cx, |view, cx| {
        (view.conversation_button().clone(), view.tasks_button().clone(), view.stops(cx))
    });
    let at = stops.iter().position(|stop| *stop == conversation).expect("the conversation button is a stop");
    assert_eq!(stops.get(at + 1), Some(&tasks), "then the tasks button: {stops:?}");
    assert_eq!(stops.get(at + 2), None, "nothing after them but the git row's, which this zone has none of");
    // Without a task, only the conversation button; without a subagent,
    // neither: the conversation is then a page.
    f.feed(&[Event::TaskRemoved { id: "t1".into() }]);
    f.cx.run_until_parked();
    let (tasks_stop, stops) = f.view.read_with(f.cx, |view, cx| (view.tasks_button().clone(), view.stops(cx)));
    assert!(!stops.contains(&tasks_stop) && stops.contains(&conversation), "{stops:?}");
}

/// The focus line names a subagent's request's buttons and the line's two,
/// as a pointer step presses them, wherever tab goes.
#[test]
fn the_focus_line_names_the_requests_and_the_lines_buttons() {
    let mut f = asking((800., 600.), 0, &["npm test"]);
    f.feed(&[Event::Task { task: task("t1", None, TaskState::Running) }]);
    f.focus_prompt();
    let mut names = Vec::new();
    for _ in 0..5 {
        f.cx.simulate_keystrokes("tab");
        let view = f.view.clone();
        names.push(f.cx.update(|window, cx| view.read(cx).focused_stop(window, cx)).unwrap_or_default());
    }
    assert_eq!(names, ["ask:1:3:reject-once", "ask:1:3:allow-once", "breadcrumb-conversation", "breadcrumb-tasks", "prompt"]);
    for name in &names[..4] {
        f.hit_or_panic(name);
    }
}

/// A subagent's state once it has ended.
fn over() -> ChildState {
    ChildState::Ended { end: ChildEnd::Completed }
}

impl Fixture {
    /// The open conversation or tasks menu's rows as words, its highlight,
    /// and whether it is open at all.
    fn menu_now(&mut self, tasks: bool) -> Option<(Vec<String>, Option<usize>)> {
        self.view.read_with(self.cx, |view, cx| {
            let dropdown = if tasks { view.tasks_menu() } else { view.conversation_menu() };
            let menu = dropdown.read(cx).menu()?.read(cx);
            Some((menu_words(menu.entries()), menu.highlighted()))
        })
    }

    /// The closed menu's own entries, which the next opening shows.
    fn menu_when_closed(&mut self, tasks: bool) -> Vec<String> {
        self.view.read_with(self.cx, |view, cx| {
            let dropdown = if tasks { view.tasks_menu() } else { view.conversation_menu() };
            menu_words(dropdown.read(cx).entries())
        })
    }
}

/// `agents-menus-hide-finished`: the conversation menu opens with the
/// ended subagents hidden behind `Show N finished`; choosing it with the
/// pointer lists them in place, the menu stays open, the row reads `Hide
/// finished` and stays highlighted, and choosing it again folds the list.
#[test]
fn the_conversation_menu_hides_finished_subagents_until_the_row_shows_them() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), child(1, None, ChildState::Running), child(2, None, over()), child(3, None, over())]);
    f.calls();
    f.press("breadcrumb-conversation");
    let (words, highlighted) = f.menu_now(false).expect("the menu is open");
    assert_eq!(words, ["Main conversation", "[Subagents]", "explorer 1", "-", "Show 2 finished"]);
    assert_eq!(highlighted, None);
    f.press("breadcrumb-conversation-item:4");
    let (words, highlighted) = f.menu_now(false).expect("choosing the row keeps the menu open");
    assert_eq!(words, ["Main conversation", "[Subagents]", "explorer 1", "explorer 2", "explorer 3", "-", "Hide finished"]);
    assert_eq!(highlighted, Some(6), "the row stays highlighted, so enter folds it again");
    assert_eq!(f.calls(), [], "nothing was shown");
    assert_eq!(f.model_shown(), Shown::Main);
    // Its hit targets follow the new rows.
    f.press("breadcrumb-conversation-item:6");
    let (words, _) = f.menu_now(false).expect("still open");
    assert_eq!(words, ["Main conversation", "[Subagents]", "explorer 1", "-", "Show 2 finished"]);
    // An expanded subagent is chosen as any is, and closes the menu.
    f.press("breadcrumb-conversation-item:4");
    f.press("breadcrumb-conversation-item:3");
    assert!(f.menu_now(false).is_none(), "a subagent's row closes the menu");
    assert_eq!(f.model_shown(), Shown::Child(ThreadId(2)));
}

/// The same from the keyboard: down to the row and enter lists them with
/// the menu open and the row highlighted; enter again folds; escape closes
/// with focus back on the button, and the next opening is folded.
#[test]
fn the_finished_row_works_from_the_keyboard_and_every_opening_is_folded() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), child(1, None, ChildState::Running), child(2, None, over())]);
    let button = f.view.read_with(f.cx, |view, _| view.conversation_button().clone());
    f.focus(&button);
    f.cx.simulate_keystrokes("enter");
    f.cx.run_until_parked();
    assert_eq!(f.menu_now(false).map(|menu| menu.0.len()), Some(5));
    // Main, explorer 1, then the row; typing its first letter is as good.
    f.cx.simulate_keystrokes("down down down");
    f.cx.run_until_parked();
    assert_eq!(f.menu_now(false).and_then(|menu| menu.1), Some(4));
    f.cx.simulate_keystrokes("enter");
    f.cx.run_until_parked();
    let (words, highlighted) = f.menu_now(false).expect("enter keeps the menu open");
    assert_eq!(words, ["Main conversation", "[Subagents]", "explorer 1", "explorer 2", "-", "Hide finished"]);
    assert_eq!(highlighted, Some(5), "the row is still highlighted");
    f.cx.simulate_keystrokes("enter");
    f.cx.run_until_parked();
    let (words, highlighted) = f.menu_now(false).expect("and so does the second");
    assert_eq!(words.last().map(String::as_str), Some("Show 1 finished"));
    assert_eq!(highlighted, Some(4));
    // Expanded again, then closed: the next opening is folded.
    f.cx.simulate_keystrokes("enter escape");
    f.cx.run_until_parked();
    assert!(f.menu_now(false).is_none(), "escape closes it");
    assert_eq!(f.focused(), Some(button.clone()), "focus back on the button");
    f.cx.simulate_keystrokes("enter");
    f.cx.run_until_parked();
    let (words, highlighted) = f.menu_now(false).expect("opens again");
    assert_eq!(words.last().map(String::as_str), Some("Show 1 finished"), "every opening starts folded");
    assert_eq!(highlighted, None);
}

/// A row that ends while the menu is open stays where it is: the open menu
/// keeps its own rows, so nothing moves under the pointer. The next opening
/// has it hidden.
#[test]
fn a_subagent_that_ends_while_the_menu_is_open_stays_until_it_closes() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), child(1, None, ChildState::Running), child(2, None, ChildState::Running)]);
    f.press("breadcrumb-conversation");
    let before = f.menu_now(false).expect("open").0;
    assert_eq!(before, ["Main conversation", "[Subagents]", "explorer 1", "explorer 2"]);
    f.feed(&[child(1, None, over())]);
    assert_eq!(f.menu_now(false).expect("still open").0, before, "the ended row didn't vanish");
    f.cx.simulate_keystrokes("escape");
    f.cx.run_until_parked();
    assert_eq!(f.menu_when_closed(false), ["Main conversation", "[Subagents]", "explorer 2", "-", "Show 1 finished"]);
}

/// The tasks menu hides ended tasks the same way, a heading with them; with
/// nothing running it holds only the row.
#[test]
fn the_tasks_menu_hides_finished_tasks_behind_the_same_row() {
    let mut f = Fixture::new();
    f.feed(&[
        ready(),
        added(1, user("go")),
        Event::Task { task: task("a", None, TaskState::Running) },
        Event::Task { task: task("b", None, TaskState::Completed) },
    ]);
    f.press("breadcrumb-tasks");
    let (words, _) = f.menu_now(true).expect("open");
    assert_eq!(words, ["[Main conversation]", "task a", "-", "Show 1 finished"]);
    f.press("breadcrumb-tasks-item:3");
    let (words, highlighted) = f.menu_now(true).expect("choosing the row keeps it open");
    assert_eq!(words, ["[Main conversation]", "task a", "task b", "-", "Hide finished"]);
    assert_eq!(highlighted, Some(4));
    f.cx.simulate_keystrokes("enter");
    f.cx.run_until_parked();
    assert_eq!(f.menu_now(true).expect("open").0, ["[Main conversation]", "task a", "-", "Show 1 finished"]);
    f.cx.simulate_keystrokes("escape");
    f.cx.run_until_parked();
    // Nothing runs any more: the row alone, and `Tasks` on the button.
    f.feed(&[Event::Task { task: task("a", None, TaskState::Failed) }]);
    assert_eq!(f.menu_when_closed(true), ["Show 2 finished"]);
    let button = f.view.read_with(f.cx, |view, _| view.tasks_button().clone());
    f.focus(&button);
    f.cx.simulate_keystrokes("enter down enter");
    f.cx.run_until_parked();
    let (words, highlighted) = f.menu_now(true).expect("open");
    assert_eq!(words, ["[Main conversation]", "task a", "task b", "-", "Hide finished"]);
    assert_eq!(highlighted, Some(4));
}

/// Expanded to more rows than the window holds, the menu scrolls and the
/// row, last of them, stays highlighted and in view.
#[test]
fn an_expanded_menu_taller_than_the_window_keeps_its_row_in_view() {
    let mut f = Fixture::new();
    let mut events = vec![ready(), added(1, user("go")), child(1, None, ChildState::Running)];
    events.extend((2..=64).map(|thread| child(thread, None, over())));
    f.feed(&events);
    f.press("breadcrumb-conversation");
    let last = f.menu_now(false).expect("open").0.len() - 1;
    f.press(&format!("breadcrumb-conversation-item:{last}"));
    f.settle();
    f.cx.run_until_parked();
    let (rows, highlighted, row, panel) = f.view.read_with(f.cx, |view, cx| {
        let menu = view.conversation_menu().read(cx).menu().expect("open").read(cx);
        let last = menu.entries().len() - 1;
        (menu.entries().len(), menu.highlighted(), menu.entry_bounds(last), menu.bounds())
    });
    assert_eq!(rows, 4 + 64 - 1 + 1 - 1 + 1, "Main, the heading, 64 subagents, a separator and the row");
    assert_eq!(highlighted, Some(rows - 1));
    let (row, panel) = (row.expect("the row was drawn"), panel.expect("the menu was drawn"));
    assert!(panel.contains(&row.center()), "the row {row:?} is outside the menu {panel:?}");
}

/// The conversation button opens its menu with enter, a choice with enter
/// shows the subagent, escape closes it with focus back on the button, and
/// typing a name's first letters highlights it.
#[test]
fn the_conversation_menu_works_from_the_keyboard() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), child(1, None, ChildState::Running)]);
    f.cx.run_until_parked();
    let button = f.view.read_with(f.cx, |view, _| view.conversation_button().clone());
    f.focus(&button);
    f.cx.simulate_keystrokes("enter");
    f.cx.run_until_parked();
    assert!(f.view.read_with(f.cx, |view, cx| view.conversation_menu().read(cx).is_open()), "enter opens it");
    f.cx.simulate_keystrokes("escape");
    f.cx.run_until_parked();
    assert!(!f.view.read_with(f.cx, |view, cx| view.conversation_menu().read(cx).is_open()), "escape closes it");
    assert_eq!(f.focused(), Some(button.clone()), "focus back on the button");

    f.cx.simulate_keystrokes("space");
    f.cx.run_until_parked();
    assert!(f.view.read_with(f.cx, |view, cx| view.conversation_menu().read(cx).is_open()), "space opens it");
    f.calls();
    // Typing the name's first letters highlights the subagent; enter shows it.
    f.cx.simulate_keystrokes("e x p");
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.calls(), [Call::Watch(Some(1))]);
    assert_eq!(f.model_shown(), Shown::Child(ThreadId(1)));
}

/// Decision 7: a subagent whose log lost entries, with none earlier to
/// fetch, starts with a marker saying how many (`142 earlier entries
/// trimmed` style); it takes no focus; main's conversation has none.
#[test]
fn a_trimmed_subagent_log_starts_with_a_marker() {
    let mut f = Fixture::new();
    f.feed(&[
        ready(),
        added(1, agent("main")),
        added(2, call("call_a", "Agent: explore", ToolStatus::Completed)),
        child(1, Some(2), ChildState::Running),
    ]);
    f.calls();
    let line = f.hit_starting("tool:");
    f.press(&line);
    let watch = f.zone.last_request();
    let page = vec![
        added(1, agent("one")).to_value(),
        added(2, agent("two")).to_value(),
        added(3, agent("three")).to_value(),
        Event::Trimmed { through: EntryId(2), dropped: 2 }.to_value(),
    ];
    f.zone.sink.thread_page(watch, ThreadId(1), page, Some(false)).unwrap();
    f.zone.sink.reply(watch, Ok(()));
    f.settle();
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("agent-trimmed").is_some(), "the marker above the first entry");
    let words = f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().subagent_trimmed());
    assert_eq!(words.map(model::trim_marker_words).as_deref(), Some("2 earlier entries trimmed"));
    assert!(f.cx.debug_bounds("agent-earlier").is_none(), "nothing earlier to fetch: not the Earlier row");
    f.cx.dispatch_action(AgentBackToMain);
    f.settle();
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("agent-trimmed").is_none(), "main has none");
}

/// Sixty-four subagents nested eight deep: the menu holds a row for each,
/// opens from the button, and its indent stops at the deepest level.
#[test]
fn sixty_four_nested_subagents_fill_the_menu_and_open_it() {
    let mut f = Fixture::new();
    let mut events = vec![ready(), added(1, user("go"))];
    for thread in 1..=64u32 {
        let parent = if thread % 8 == 1 { None } else { Some(ThreadId(thread - 1)) };
        events.push(Event::Child {
            child: Child { thread: ThreadId(thread), parent, name: format!("agent {thread}"), task: String::new(), call: None, state: ChildState::Running },
        });
    }
    f.feed(&events);
    f.cx.run_until_parked();
    let (rows, deepest) = f.view.read_with(f.cx, |view, cx| {
        let entries = view.conversation_menu().read(cx).entries();
        let items: Vec<_> = entries.iter().filter_map(|entry| entry.item()).collect();
        (items.len(), items.iter().map(|item| item.indent).max())
    });
    assert_eq!(rows, 65, "Main and the sixty-four");
    assert_eq!(deepest, Some(7));
    let button = f.view.read_with(f.cx, |view, _| view.conversation_button().clone());
    f.focus(&button);
    f.cx.simulate_keystrokes("enter");
    f.cx.run_until_parked();
    assert!(f.view.read_with(f.cx, |view, cx| view.conversation_menu().read(cx).is_open()));
}

/// 5.3: a task of another subagent than the one shown, chosen from the
/// tasks menu, shows its owner and opens its sheet, which names it.
#[test]
fn a_task_of_another_subagent_shows_its_owner_and_opens_its_sheet() {
    let mut f = Fixture::new();
    let mut owned = task("t9", None, TaskState::Running);
    owned.thread = Some(ThreadId(2));
    f.feed(&[ready(), added(1, user("go")), child(1, None, ChildState::Running), child(2, None, ChildState::Running)]);
    f.feed(&[Event::Task { task: owned }]);
    f.cx.run_until_parked();
    // A third conversation is shown: the task is another subagent's.
    f.press("breadcrumb-conversation");
    f.press("breadcrumb-conversation-item:2");
    assert_eq!(f.model_shown(), Shown::Child(ThreadId(1)));
    let entries = f.view.read_with(f.cx, |view, cx| view.tasks_menu().read(cx).entries().to_vec());
    assert_eq!(menu_words(&entries), ["[explorer 2]", "task t9"]);
    f.calls();
    f.press("breadcrumb-tasks");
    f.press("breadcrumb-tasks-item:1");
    f.cx.run_until_parked();
    assert_eq!(f.model_shown(), Shown::Child(ThreadId(2)), "its owner is shown");
    assert!(f.cx.debug_bounds("ui-sheet-footer").is_some(), "its sheet is open");
    // Its lines: the owner, the kind, the state and the description.
    let lines = f.view.read_with(f.cx, |view, cx| view.sheet_scroller.read(cx).item_count());
    assert_eq!(lines, 4);
}

/// The sheet of a task that has a tool call names the conversation that owns
/// it too, under the call's title: a subagent's name, or `Main
/// conversation`; a call that started no task says nothing of one.
#[test]
fn a_tasks_call_sheet_names_the_conversation_that_owns_it() {
    let described = |f: &mut Fixture| {
        assert!(f.cx.debug_bounds("ui-sheet-description").is_some(), "the description is drawn");
        f.view.read_with(f.cx, |view, _| view.sheet_head.clone()).and_then(|head| head.description).map(|text| text.to_string())
    };
    let mut f = Fixture::new();
    subagent_shown(&mut f, "main text", ["sub one", "sub two"]);
    let watching = added(3, call("call_w", "npm run watch", ToolStatus::InProgress)).to_value();
    f.zone.sink.thread_transcript(ThreadId(1), vec![watching]).unwrap();
    let theirs = BackgroundTask { thread: Some(ThreadId(1)), ..task("t1", Some(3), TaskState::Running) };
    f.feed(&[Event::Task { task: theirs }, Event::Task { task: task("t2", Some(2), TaskState::Completed) }]);
    f.cx.run_until_parked();
    // The ended task is behind `Show 1 finished`, the last row of the menu.
    for (finished, item, words) in
        [(false, 1, "Shell, running, started by explorer 1"), (true, 1, "Shell, completed, started by Main conversation")]
    {
        f.press("breadcrumb-tasks");
        if finished {
            f.press("breadcrumb-tasks-item:3");
        }
        f.press(&format!("breadcrumb-tasks-item:{item}"));
        f.cx.run_until_parked();
        assert_eq!(described(&mut f).as_deref(), Some(words));
        f.cx.simulate_keystrokes("escape");
        f.settle();
    }
}

/// 5.4: an answer for a request the zone no longer holds (settled, or one
/// it never held) is refused before it is sent; a second press ahead of the
/// settle is the core's to refuse as already answered (its own tests), as
/// for a request of the main conversation.
#[test]
fn an_answer_to_a_request_that_is_gone_is_refused() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), child(1, None, ChildState::Running)]);
    f.feed(&[ask_event(1, 3, "npm test")]);
    f.cx.run_until_parked();
    f.calls();
    f.rest();
    f.press("ask:1:3:allow-once");
    assert_eq!(f.calls(), [Call::AnswerIn(1, 3, Some("allow-once".into()))]);
    f.feed(&[Event::AskSettled { thread: ThreadId(1), entry: EntryId(3) }]);
    let agent = f.zone.agent.clone();
    for (thread, entry, option) in [(1, 3, "allow-once"), (2, 3, "allow-once"), (1, 4, "reject-once")] {
        f.cx.update(|_, cx| agent.update(cx, |agent, cx| agent.answer_ask(ThreadId(thread), EntryId(entry), option, cx)));
    }
    assert_eq!(f.calls(), [], "nothing is sent for a request that isn't held");
}

/// 5.4: from the keyboard, enter on a request's focused button answers it,
/// with its thread.
#[test]
fn enter_on_a_subagents_request_button_answers_it() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), child(1, None, ChildState::Running)]);
    f.feed(&[ask_event(1, 3, "npm test")]);
    f.cx.run_until_parked();
    let allow = f.view.read_with(f.cx, |view, _| view.ask_handle(ThreadId(1), EntryId(3), "allow-once").cloned()).expect("a button");
    f.focus(&allow);
    f.calls();
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.calls(), [Call::AnswerIn(1, 3, Some("allow-once".into()))]);
}

/// Asks `titles[n]` of subagents 1, 2, …, all with entry 3, in a window of
/// `size`, after a conversation of `lines` messages, long enough ago that a
/// press counts.
pub(super) fn asking(size: (f32, f32), lines: u64, titles: &[&str]) -> Fixture {
    let mut f = Fixture::new();
    f.cx.simulate_resize(gpui::size(px(size.0), px(size.1)));
    let mut events = vec![ready(), added(1, user("go"))];
    events.extend((0..lines).map(|n| added(n + 2, agent("a line of text"))));
    let threads = 1..=titles.len() as u32;
    events.extend(threads.clone().map(|thread| child(thread, None, ChildState::Running)));
    events.extend(threads.zip(titles).map(|(thread, title)| ask_event(thread, 3, title)));
    f.feed(&events);
    f.cx.run_until_parked();
    f.rest();
    f.calls();
    f
}

fn ask_button(f: &mut Fixture, thread: u32, option: &str) -> FocusHandle {
    f.view.read_with(f.cx, |view, _| view.ask_handle(ThreadId(thread), EntryId(3), option).cloned()).expect("a button")
}

/// Where the last frame drew subagent `thread`'s request, if it did, and the
/// conversation's view.
fn ask_drawn(f: &mut Fixture, thread: u32) -> (Option<gpui::Bounds<Pixels>>, gpui::Bounds<Pixels>) {
    let item = f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().ask_item(ThreadId(thread), EntryId(3))).expect("it waits");
    drawn(f, item)
}

/// Click `count` of a run of clicks at `at`, where the pointer is already.
fn click(f: &mut Fixture, at: gpui::Point<Pixels>, count: usize) {
    let (button, modifiers) = (gpui::MouseButton::Left, Modifiers::none());
    f.cx.simulate_event(gpui::MouseDownEvent { button, position: at, modifiers, click_count: count, first_mouse: false });
    f.cx.simulate_event(gpui::MouseUpEvent { button, position: at, modifiers, click_count: count });
    f.settle();
}

/// A double click on one request answers that one alone, though the settled
/// one leaves the list between the two clicks and another subagent's comes
/// under the pointer; with a short conversation and a long one, whichever is
/// pressed, and with no settle between.
#[test]
fn a_double_click_on_one_request_never_answers_another() {
    let mut slid = 0;
    for lines in [0, 40] {
        for thread in [1, 2] {
            for settles in [false, true] {
                let mut f = asking((800., 600.), lines, &["npm test", "rm -r build"]);
                let at = f.hit_or_panic(&format!("ask:{thread}:3:allow-once"));
                f.cx.simulate_mouse_move(at, None, Modifiers::none());
                click(&mut f, at, 1);
                if settles {
                    f.feed(&[Event::AskSettled { thread: ThreadId(thread), entry: EntryId(3) }]);
                    f.cx.run_until_parked();
                    let other = f.hit_or_panic(&format!("ask:{}:3:allow-once", 3 - thread));
                    slid += u32::from((other.y - at.y).abs() < px(8.));
                }
                click(&mut f, at, 2);
                assert_eq!(
                    f.calls(),
                    [Call::AnswerIn(thread, 3, Some("allow-once".into()))],
                    "lines={lines} thread={thread} settles={settles}"
                );
            }
        }
    }
    assert!(slid > 0, "another request's button came under the pointer");
}

/// Tab onto any of the subagents' requests brings it into view whole, first
/// to last, more than fit, and enter answers the one the person sees; one
/// already in view moves nothing.
#[test]
fn tab_to_a_subagents_request_brings_it_whole_into_view() {
    let titles: Vec<String> = (1..=9).map(|n| format!("cmd {n}")).collect();
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    let mut f = asking((800., 400.), 0, &titles);
    assert_eq!(ask_drawn(&mut f, 1).0, None, "more than the view shows");
    f.focus_prompt();
    for thread in 1..=9 {
        for option in ["reject-once", "allow-once"] {
            let before = ask_drawn(&mut f, thread).0;
            f.cx.simulate_keystrokes("tab");
            f.settle();
            f.cx.run_until_parked();
            let button = ask_button(&mut f, thread, option);
            assert_eq!(f.focused(), Some(button), "{thread} {option}");
            let (bounds, viewport) = ask_drawn(&mut f, thread);
            let bounds = bounds.unwrap_or_else(|| panic!("request {thread} isn't drawn"));
            assert!(
                bounds.top() >= viewport.top() - px(0.5) && bounds.bottom() <= viewport.bottom() + px(0.5),
                "request {thread}, {bounds:?}, whole in {viewport:?}"
            );
            if option == "allow-once" {
                assert_eq!(before, Some(bounds), "in view already: nothing moves");
            }
            f.calls();
            f.cx.simulate_keystrokes("enter");
            f.settle();
            assert_eq!(f.calls(), [Call::AnswerIn(thread, 3, Some(option.into()))]);
        }
    }
}

/// A focused request scrolled out of view gives focus to the prompt, as one
/// of the main conversation's does: nothing is answered, it still waits, and
/// what is typed next is the prompt's.
#[test]
fn scrolling_a_focused_subagents_request_out_of_view_gives_focus_to_the_prompt() {
    let mut f = asking((800., 400.), 40, &["npm test"]);
    let reject = ask_button(&mut f, 1, "reject-once");
    f.cx.simulate_keystrokes("tab");
    f.settle();
    assert_eq!(f.focused(), Some(reject), "on the request");
    page_up(&mut f);
    page_up(&mut f);
    assert_eq!(ask_drawn(&mut f, 1).0, None, "out of view");
    let prompt = f.prompt_handle();
    assert_eq!(f.focused(), Some(prompt));
    f.cx.simulate_input("typed");
    assert_eq!(f.draft(), "typed");
    assert!(f.calls().is_empty(), "nothing answered");
}

/// A request arriving takes no key meant for the prompt: with the prompt
/// focused and a draft typed, focus stays there, and typing goes on.
#[test]
fn a_request_arriving_leaves_the_prompts_keys_alone() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), child(1, None, ChildState::Running)]);
    f.focus_prompt();
    f.cx.simulate_input("he");
    let prompt = f.prompt_handle();
    f.feed(&[ask_event(1, 3, "npm test")]);
    f.cx.run_until_parked();
    assert_eq!(f.focused(), Some(prompt), "focus stays in the prompt");
    f.cx.simulate_input("llo");
    assert_eq!(f.draft(), "hello", "the keys went to the prompt");
    assert!(f.calls().is_empty(), "nothing was answered");
}
