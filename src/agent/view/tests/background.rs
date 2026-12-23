//! Subagents, background tasks and the goal in the zone, in a GPUI test
//! window (OpenSpec change `agents-air-background-work`, tasks 6.2, 6.5
//! and 6.6).

use super::*;
use crate::actions::{AgentBackToMain, AgentClearGoal, AgentNextSubagent, AgentPauseGoal};
use crate::agent::model::Shown;
use crate::agent::test_support::agent;
use crate::agent::transcript::{
    BackgroundTask, Child, ChildLog, ChildState, Goal, GoalAction, GoalStatus, TaskKind, TaskState, ThreadId, ToolKind,
    ToolStatus,
};

fn child(thread: u32, call: Option<u64>, state: ChildState) -> Event {
    Event::Child {
        child: Child {
            thread: ThreadId(thread),
            parent: None,
            name: format!("explorer {thread}"),
            task: "Look around".into(),
            call: call.map(EntryId),
            state,
            log: ChildLog::Kept,
        },
    }
}

fn task(id: &str, call: Option<u64>, state: TaskState) -> BackgroundTask {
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
    assert_eq!((running.thread, running.status, running.description), (ThreadId(1), TraceStatus::Running, None));
    f.hit_starting("tool:2");
    f.feed(&[child(1, Some(2), ChildState::Blocked)]);
    let ToolLine::Subagent(waits) = line(&mut f) else { panic!("not a subagent's line") };
    assert_eq!(waits.description.as_deref(), Some("waiting for approval"));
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

/// 6.2 (decision 9): the trigger says what runs, and the menu lists the
/// conversations and the tasks under their labels, the shown one checked;
/// choosing a subagent's row shows it.
#[test]
fn the_background_menu_lists_the_conversations_and_the_tasks() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go"))]);
    assert!(f.cx.debug_bounds("agent-background").is_none(), "no menu without background work");
    f.feed(&[child(1, None, ChildState::Running), Event::Task { task: task("t1", None, TaskState::Running) }]);
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("agent-background").is_some(), "the menu at the row's end");
    let label = f.view.read_with(f.cx, |view, _| view.background_label.borrow().clone());
    assert_eq!(label.as_deref(), Some("1 subagent, 1 task running"));
    let entries = f.view.read_with(f.cx, |view, cx| view.background_menu().read(cx).entries().to_vec());
    let words: Vec<String> = entries
        .iter()
        .map(|entry| match entry {
            MenuEntry::Label(text) => format!("[{text}]"),
            MenuEntry::Item(item) => item.label.to_string(),
            MenuEntry::Separator => "-".into(),
        })
        .collect();
    assert_eq!(words, ["[Conversations]", "Main conversation", "explorer 1", "-", "[Background tasks]", "task t1"]);

    f.calls();
    f.press("background");
    f.press("background-item:2");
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
    // The menu's task row: its sheet, focus in it.
    f.press("background");
    f.press("background-item:1");
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("ui-sheet-footer").is_some(), "the footer holds Stop");
    let lines = f.view.read_with(f.cx, |view, cx| view.sheet_scroller.read(cx).item_count());
    assert_eq!(lines, 3, "its kind, state and description");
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

/// 6.6 (G26, decision 9): while a subagent shows, the directory's crumb
/// carries a destructive `waiting` badge when the main conversation waits
/// on a permission; none once it is answered.
#[test]
fn a_waiting_conversations_crumb_carries_a_badge() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), child(1, None, ChildState::Running)]);
    f.zone.agent.update(f.cx, |agent, cx| agent.show(Shown::Child(ThreadId(1)), cx));
    f.settle();
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("breadcrumb-item-1").is_some(), "the subagent's crumb");
    assert!(f.cx.debug_bounds("breadcrumb-badge-0").is_none(), "main doesn't wait");
    f.feed(&[Event::Turn { state: TurnState::Blocked }, added(2, permission())]);
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("breadcrumb-badge-0").is_some(), "main waits: its crumb has the badge");
    assert!(f.outline().contains(WAITING_BADGE), "{}", f.outline());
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

