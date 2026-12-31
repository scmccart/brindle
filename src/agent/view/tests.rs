//! `AgentView` in a test window, over an `Agent` fed through a real sink
//! with fake requests (tasks 5.1, 5.2 and 5.3).

use std::time::Duration;

use gpui::{AnyElement, EntityInputHandler as _, FocusHandle, VisualTestContext, px};

use super::*;
use crate::agent::tool::INPUT_LINES;
use crate::agent::test_support::{Call, FAKE_PROFILE, Zone, added, app, ready, set_config, settle, user};
use crate::agent::transcript::{
    AgentState, Continuation, Conversation, Entry, Event, HoldReason, PermissionOption, PermissionOutcome, Slot, StopReason,
    TurnState,
};

/// The zone over Brindle's client and a real core.
mod real_core;

/// A question's card, its row, and the agent's own turn (OpenSpec change
/// `agents-form-elicitation`, tasks 5.2 to 5.7).
mod question;

/// Subagents, background tasks and the goal in the zone (OpenSpec change
/// `agents-air-background-work`, tasks 6.2, 6.5 and 6.6).
mod background;

/// Presses on a request that just moved or came (OpenSpec change
/// `agents-moved-request-guard`).
mod moved;

/// Selecting and copying the conversation's text (OpenSpec change
/// `agents-chat-selection`, tasks 3.3 and 3.4).
mod selection;

/// A user message as one bubble, trimmed past a size with its sheet
/// (OpenSpec change `agents-user-bubble-one-part`, tasks 3.2 to 3.4).
mod message;

/// The `Remote` button after the options (OpenSpec change
/// `agents-remote-control`, tasks 5.1 and 5.2).
mod remote;

/// The `Rules` button after it, and a call that a rule decided (OpenSpec
/// change `agents-permission-rules`, tasks 6.1 and 6.2).
mod rules;

/// The git row below the breadcrumb's row (OpenSpec change
/// `agents-git-status`, task 5.1).
mod git;

/// The context card and the git row's card take the pointer from what
/// they are drawn over.
mod hover_card;

/// A table's copy buttons and the two palette commands (OpenSpec change
/// `agents-table-copy`, tasks 2.1 and 4.1).
mod tables;

/// Code highlighting: the background job's turn and what blocks draw
/// (OpenSpec change `agents-code-highlighting`, tasks 4.1 to 4.4).
mod highlight;

/// What highlighting costs and holds, by counts (same change).
mod highlight_bounds;

/// The copy button of every place the zone draws code (same change).
mod code_copy;

/// Lists in the prompt input: enter, ctrl-enter, tab and shift-tab
/// (OpenSpec change `agents-prompt-list-editing`, tasks 3.1 and 3.2).
mod list;

/// What is typed or attached before a prompt is answered (issue #337).
mod in_flight;

/// A Brindle command entered while a prompt waits for its answer (OpenSpec
/// change `agents-enter-while-sending`).
mod command_ahead;

/// A large paste attached with a marker in the prompt input's text
/// (OpenSpec change `agents-prompt-paste-attachment`).
mod paste;

/// Files an agent sent, and showing one in its folder (OpenSpec change
/// `agents-mcp-server`, task 5.4).
mod sent;

struct Fixture {
    zone: Zone,
    view: Entity<AgentView>,
    cx: &'static mut VisualTestContext,
}

impl Fixture {
    fn new() -> Self {
        Self::with_config(None)
    }

    /// A fixture whose app's config is `config` (`None`: the default).
    fn with_config(config: Option<&str>) -> Self {
        let mut app = app();
        if let Some(config) = config {
            set_config(config, &mut app);
        }
        let zone = Zone::new(None, &mut app);
        Self::over(zone, app)
    }

    /// A fixture under `config` whose zone is of its profile `name`, made
    /// as a spawn makes one ([`Zone::of_profile`]).
    fn of_profile(config: &str, name: &str) -> Self {
        let mut app = app();
        set_config(config, &mut app);
        let zone = Zone::of_profile(name, &mut app);
        Self::over(zone, app)
    }

    fn over(zone: Zone, mut app: gpui::TestAppContext) -> Self {
        let agent = zone.agent.clone();
        let (view, cx) = app.add_window_view(|window, cx| AgentView::new(agent, Theme::default(), None, window, cx));
        let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
        let mut this = Self { zone, view, cx };
        this.focus_prompt();
        this
    }

    fn feed(&mut self, events: &[Event]) {
        self.zone.feed(events);
        self.settle();
    }

    fn settle(&mut self) {
        settle(self.cx);
    }

    /// `key` goes down, as a held key's repeat with `is_held`, and stays
    /// down: `simulate_keystrokes` sends no key-up either.
    fn key_down(&mut self, key: &'static str, is_held: bool) {
        let keystroke = gpui::Keystroke::parse(key).expect("a keystroke");
        self.cx.simulate_event(gpui::KeyDownEvent { keystroke, is_held, prefer_character_input: false });
        self.settle();
    }

    fn key_up(&mut self, key: &'static str) {
        let keystroke = gpui::Keystroke::parse(key).expect("a keystroke");
        self.cx.simulate_event(gpui::KeyUpEvent { keystroke });
        self.settle();
    }

    fn prompt_handle(&mut self) -> FocusHandle {
        self.view.read_with(self.cx, |view, cx| view.focus_handle(cx))
    }

    fn focus(&mut self, handle: &FocusHandle) {
        self.cx.update(|window, cx| window.focus(handle, cx));
        self.cx.run_until_parked();
    }

    fn focus_prompt(&mut self) {
        let prompt = self.prompt_handle();
        self.focus(&prompt);
    }

    fn focused(&mut self) -> Option<FocusHandle> {
        self.cx.update(|window, cx| window.focused(cx))
    }

    fn row_stops(&mut self) -> Vec<FocusHandle> {
        self.view.read_with(self.cx, |view, cx| view.prompt.read(cx).row_stops())
    }

    fn stop_button(&mut self) -> Option<FocusHandle> {
        self.view.read_with(self.cx, |view, cx| view.prompt.read(cx).stop_button())
    }

    fn draft(&mut self) -> String {
        self.view.read_with(self.cx, |view, cx| view.prompt.read(cx).text(cx).to_string())
    }

    fn reason(&mut self) -> Option<SharedString> {
        self.view.read_with(self.cx, |view, cx| view.prompt.read(cx).reason().cloned())
    }

    fn queued(&mut self) -> Option<Queued> {
        self.view.read_with(self.cx, |view, cx| view.prompt.read(cx).queued().cloned())
    }

    /// Presses tab `times` times from where focus is, noting each stop.
    fn tabs(&mut self, times: usize) -> Vec<FocusHandle> {
        (0..times)
            .map(|_| {
                self.cx.simulate_keystrokes("tab");
                self.focused().expect("a stop has focus")
            })
            .collect()
    }

    fn calls(&self) -> Vec<Call> {
        self.zone.take_calls()
    }

    /// Records the view's named elements from now on, as `main` does for a
    /// run with an `@` step (`brindle_ui::enable_hit_targets`), and draws a
    /// frame that records them. The view is the window's root here, with no
    /// `Workspace` to clear the window's records as it renders, so the
    /// fixture clears them before the one frame it draws.
    fn record_hits(&mut self) {
        self.cx.update(|window, cx| {
            brindle_ui::enable_hit_targets(cx);
            brindle_ui::clear_hit_targets(window, cx);
            window.draw(cx).clear(cx);
        });
    }

    /// The names the frame drawn now records, in the order they painted.
    fn hit_names(&mut self) -> Vec<String> {
        self.record_hits();
        self.cx.update(|window, cx| brindle_ui::hit_targets(window, cx).iter().map(|record| record.name.to_string()).collect())
    }

    /// Where a pointer step naming `name` (without the `@`) presses in a
    /// frame drawn now: resolved as the runner resolves it
    /// (`pointer_hook::resolve`), with no zone active (the view stands
    /// alone, so its names take no zone).
    fn hit(&mut self, name: &str) -> Result<gpui::Point<Pixels>, crate::pointer_hook::Miss> {
        use crate::pointer_hook::{PointerAction, PointerStep, Recorded, resolve};
        let step = PointerStep::parse(&format!("@{name}"), PointerAction::Hover).unwrap_or_else(|why| panic!("@{name}: {why}"));
        self.record_hits();
        self.cx.update(|window, cx| {
            let records: Vec<Recorded> = brindle_ui::hit_targets(window, cx)
                .iter()
                .filter_map(|record| Recorded::new(&record.name, record.bounds, record.hidden))
                .collect();
            resolve(&records, &step.target, None, None)
        })
    }

    /// [`Fixture::hit`], or a panic naming the miss and the frame's names.
    fn hit_or_panic(&mut self, name: &str) -> gpui::Point<Pixels> {
        match self.hit(name) {
            Ok(at) => at,
            Err(miss) => panic!("@{name} missed ({}); recorded: {:?}", miss.word(), self.hit_names()),
        }
    }

    /// A `--hover @NAME` step: the pointer moves over the element.
    fn hover(&mut self, name: &str) {
        let at = self.hit_or_panic(name);
        self.cx.simulate_mouse_move(at, None, Modifiers::none());
        self.settle();
    }

    /// Half a second goes by, after which a press on a request that hasn't
    /// moved counts (OpenSpec change `agents-moved-request-guard`).
    fn rest(&mut self) {
        self.cx.executor().advance_clock(Duration::from_millis(500));
        self.settle();
    }

    /// A `--click @NAME` step: a move to the element, then a press and
    /// release of the left button there.
    fn press(&mut self, name: &str) {
        let at = self.hit_or_panic(name);
        self.cx.simulate_mouse_move(at, None, Modifiers::none());
        self.cx.simulate_mouse_down(at, gpui::MouseButton::Left, Modifiers::none());
        self.cx.simulate_mouse_up(at, gpui::MouseButton::Left, Modifiers::none());
        self.settle();
    }
}

fn working() -> Event {
    Event::Turn { state: TurnState::Working }
}

fn ended(stop: StopReason) -> Event {
    Event::Turn { state: TurnState::Ended { stop } }
}

fn slot(slot: Slot) -> Event {
    Event::Queue { slot }
}

fn waiting() -> Slot {
    Slot::waiting("next")
}

fn held() -> Slot {
    Slot::held("next", HoldReason::Cancelled)
}

fn permission() -> Entry {
    let option = |id: &str, name: &str, kind| PermissionOption { id: id.into(), name: name.into(), kind, cut: false };
    Entry::Permission {
        call: Some("call_1".into()),
        title: "Run cargo test?".into(),
        description: None,
        asks: None,
        options: vec![
            option("reject-once", "Reject", PermissionKind::RejectOnce),
            option("allow-once", "Allow once", PermissionKind::AllowOnce),
        ],
        outcome: None,
    }
}

/// Codex's longest option, from its captures: 198 characters.
const CODEX_OPTION: &str = "Yes, and don't ask again for commands that start with `Get-Content -LiteralPath \"C:\\Users\\user\\AppData\\Local\\brindle-capture-33aa3211\\cache\\attachments\\20261128-18ec3b74e239dba8\\1\" -Tail 5`";

/// A request whose options are a short reject, Codex's long one, an option
/// of 4,096 characters (the server's bound), and a short allow.
fn permission_with_long_options() -> Entry {
    let option = |id: &str, name: &str, kind| PermissionOption { id: id.into(), name: name.into(), kind, cut: false };
    let Entry::Permission { call, title, description, asks, outcome, .. } = permission() else { unreachable!() };
    let options = vec![
        option("reject-once", "No", PermissionKind::RejectOnce),
        option("allow-always", CODEX_OPTION, PermissionKind::AllowAlways),
        option("allow-hostile", &"word ".repeat(819), PermissionKind::AllowAlways),
        option("allow-once", "Yes, proceed", PermissionKind::AllowOnce),
    ];
    Entry::Permission { call, title, description, asks, options, outcome }
}

/// `agents-zone-attention` decision 4: an allow option is destructive, a
/// reject an outline. (The working row's splice is the model's now,
/// `model/blocks.rs`' `the_working_rows_splice_inserts_removes_or_leaves_it`.)
#[test]
fn the_permission_variants() {
    assert_eq!(permission_variant(PermissionKind::AllowOnce), ButtonVariant::Destructive);
    assert_eq!(permission_variant(PermissionKind::AllowAlways), ButtonVariant::Destructive);
    assert_eq!(permission_variant(PermissionKind::RejectOnce), ButtonVariant::Outline);
    assert_eq!(permission_variant(PermissionKind::RejectAlways), ButtonVariant::Outline);
}

/// `agents-zone-attention` decisions 1 and 2: the working row is the
/// scroller's last item after a prompt, follows a tool call in progress,
/// hides while a permission waits (which is drawn destructive), reads
/// `Stopping…` while a cancel is on its way and goes at the end, the view
/// wanting the motion clock exactly while it shows.
#[test]
fn the_working_row_ends_the_conversation_while_the_turn_works() {
    let mut f = Fixture::new();
    let shown = |f: &mut Fixture| {
        f.view.read_with(f.cx, |view, cx| {
            let model = view.agent.read(cx).model();
            let (blocks, working) = (model.blocks().len(), model.working_row());
            let items = view.scroller.read(cx).item_count();
            assert!(items == blocks || items == blocks + 1, "{items} items for {blocks} blocks");
            // A live step group's summary stands for the row
            // (`agents-tool-steps` decision 3).
            let row = model.tail_now().contains(&TailItem::Working);
            assert_eq!(items == blocks + 1, row, "the row is the last item exactly while it shows");
            assert!(!row || working.is_some());
            working.map(|row| row.text().to_string())
        })
    };
    let running = |f: &mut Fixture| f.cx.update(|_, cx| Motion::running(cx));
    f.feed(&[ready()]);
    assert_eq!(shown(&mut f), None);
    assert!(!running(&mut f));
    f.feed(&[added(1, user("hi")), working()]);
    assert_eq!(shown(&mut f).as_deref(), Some("Working…"));
    assert!(running(&mut f), "the view wants the clock");
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("agent-working").is_some(), "the row is drawn");
    let tool = |status| {
        Entry::tool("call_1".into(), "Read main.rs".into(), crate::agent::transcript::ToolKind::Read, status)
    };
    f.feed(&[added(2, tool(crate::agent::transcript::ToolStatus::InProgress))]);
    assert_eq!(shown(&mut f).as_deref(), Some("Working…"), "a running call shimmers on its own line");
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("agent-working").is_none(), "the call's step group stands for the row");
    assert!(f.cx.debug_bounds("chain-of-thought").is_some(), "its summary is drawn");
    assert!(running(&mut f), "the summary runs on the clock");
    f.feed(&[Event::Turn { state: TurnState::Blocked }, added(3, permission())]);
    assert_eq!(shown(&mut f), None, "the permission row is the call to action");
    assert!(!running(&mut f));
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("confirmation-destructive").is_some(), "a pending request is drawn as a risk");
    f.feed(&[
        Event::Answered {
            id: EntryId(3),
            outcome: crate::agent::transcript::PermissionOutcome::Selected { option: "reject-once".into() },
        },
        working(),
    ]);
    assert_eq!(shown(&mut f).as_deref(), Some("Working…"), "back once answered");
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("confirmation-destructive").is_none(), "answered, the request draws nothing");
    f.feed(&[Event::Turn { state: TurnState::Cancelling }]);
    assert_eq!(shown(&mut f).as_deref(), Some("Stopping…"));
    f.feed(&[ended(StopReason::Cancelled)]);
    assert_eq!(shown(&mut f), None, "gone at the end");
    assert!(!running(&mut f), "the view stopped wanting the clock");

    // A view released while its row shows doesn't keep wanting the clock.
    f.feed(&[added(4, user("again")), working()]);
    let agent = f.zone.agent.clone();
    let second = f.cx.update(|window, cx| cx.new(|cx| AgentView::new(agent, Theme::default(), None, window, cx)));
    let id = second.entity_id();
    assert!(f.cx.update(|_, cx| Motion::wants(id, cx)), "a new view of a working zone wants it");
    drop(second);
    f.cx.update(|_, _| {});
    f.cx.run_until_parked();
    assert!(!f.cx.update(|_, cx| Motion::wants(id, cx)), "released, it no longer wants the clock");
    assert!(running(&mut f), "the first view still does");
}

/// OpenSpec change `agents-zone-focus-and-scroll` decision 5 (E-6): one
/// paced chunk that ends the session while the working row shows, then adds
/// a notice, leaves the scroller with exactly the model's items, the notice
/// drawn and the row gone.
#[test]
fn an_exit_and_a_notice_in_one_chunk_leave_no_empty_item() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("hi")), working()]);
    let counts = |f: &mut Fixture| {
        f.view.read_with(f.cx, |view, cx| (view.scroller.read(cx).item_count(), view.agent.read(cx).model().item_count()))
    };
    assert_eq!(counts(&mut f), (2, 2), "the block and the row");
    // Both reach the agent's loop before it runs: one chunk.
    f.zone.sink.exited(Some(0));
    f.zone.feed(&[added(2, Entry::Notice { level: NoticeLevel::Warning, weight: crate::agent::transcript::NoticeWeight::Normal, text: "the agent exited".into() })]);
    f.settle();
    assert_eq!(counts(&mut f), (2, 2), "the block and the notice, no stale row");
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("agent-working").is_none(), "the row is gone");
}

/// `agents-transcript-verbosity` 4.1: at `normal` a zone doesn't draw a
/// detail notice; Toggle Detail Notices draws it, a second zone is left as
/// it was, and a saved `transcript` reaches the open zone.
#[test]
fn toggle_detail_notices_draws_the_hidden_notices_of_that_zone_alone() {
    use crate::agent::transcript::NoticeWeight;
    let detail = Entry::Notice {
        level: NoticeLevel::Warning,
        weight: NoticeWeight::Detail,
        text: "the agent offered 112 commands; 100 are kept".into(),
    };
    let mut first = Fixture::new();
    let mut second = Fixture::new();
    for f in [&mut first, &mut second] {
        f.feed(&[ready(), added(1, user("hi")), added(2, detail.clone())]);
    }
    let notices = |f: &mut Fixture| {
        f.zone.agent.read_with(f.cx, |agent, _| {
            agent.model().blocks().iter().filter(|b| matches!(b.body, BlockBody::Notice { .. })).count()
        })
    };
    assert_eq!((notices(&mut first), notices(&mut second)), (0, 0), "hidden at normal");
    first.cx.dispatch_action(crate::actions::ToggleDetailNotices);
    first.settle();
    assert_eq!((notices(&mut first), notices(&mut second)), (1, 0), "drawn in the first zone only");
    first.cx.dispatch_action(crate::actions::ToggleDetailNotices);
    first.settle();
    assert_eq!(notices(&mut first), 0, "hidden again");

    let mut verbose = Fixture::with_config(Some("[agent]\ntranscript = \"verbose\""));
    verbose.feed(&[ready(), added(1, user("hi")), added(2, detail)]);
    assert_eq!(notices(&mut verbose), 1, "verbose draws it from the start");
}

/// `agents-exit-command` 4.2: a row of Brindle's own (an option command or
/// a zone command) carries the `Brindle` badge, the agent's own none.
#[test]
fn brindles_commands_carry_a_badge_and_the_agents_do_not() {
    use crate::agent::commands::{ZoneOffers, completion};
    use crate::agent::transcript::SlashCommand;
    let agent = [SlashCommand { name: "compact".into(), description: "Free up context".into(), hint: None, skill: None, sets: None, prefix: false }];
    let list = completion("/", 1, &agent, &[], ZoneOffers::NONE).expect("a list");
    let badges: Vec<(String, Option<String>)> = super::suggestions_of(&list)
        .rows
        .into_iter()
        .map(|row| (row.label.to_string(), row.badge.map(|badge| badge.to_string())))
        .collect();
    assert_eq!(badges, [("/compact".to_string(), None), ("/exit".to_string(), Some("Brindle".to_string()))]);
}

/// `agents-air-codex` 5.1: a command whose option holds its value carries
/// the `On` badge; off, none.
#[test]
fn a_command_whose_option_is_on_carries_the_on_badge() {
    use crate::agent::commands::{ZoneOffers, completion};
    use crate::agent::transcript::{OptionCategory, OptionChoice, OptionControl, SessionOption, SetsOption, SlashCommand};
    let plan = [SlashCommand {
        name: "plan".into(),
        description: "Plan first".into(),
        hint: None,
        skill: None,
        sets: Some(SetsOption { option: "collaboration_mode".into(), value: "plan".into(), reset: Some("default".into()) }),
        prefix: false,
    }];
    let choice = |value: &str| OptionChoice { value: value.into(), name: value.into(), description: None, group: None, efforts: None, mode: None };
    let mode = |current: &str| SessionOption {
        id: "collaboration_mode".into(),
        name: "Collaboration mode".into(),
        description: None,
        category: OptionCategory::Other { name: "collaboration_mode".into() },
        kind: OptionControl::Select { current: current.into(), choices: vec![choice("default"), choice("plan")] },
        default: None,
        recommended: None,
    };
    let badge = |current: &str| {
        let list = completion("/pl", 3, &plan, &[mode(current)], ZoneOffers::NONE).expect("a list");
        super::suggestions_of(&list).rows.into_iter().map(|row| row.badge.map(|badge| badge.to_string())).collect::<Vec<_>>()
    };
    assert_eq!(badge("plan"), [Some("On".to_string())]);
    assert_eq!(badge("default"), [None]);
}

/// The agent's order put allow first: the row turns it round.
fn permission_allow_first() -> Entry {
    let option = |id: &str, name: &str, kind| PermissionOption { id: id.into(), name: name.into(), kind, cut: false };
    Entry::Permission {
        call: Some("call_1".into()),
        title: "Run cargo test?".into(),
        description: None,
        asks: None,
        options: vec![
            option("allow-once", "Allow once", PermissionKind::AllowOnce),
            option("reject-once", "Reject", PermissionKind::RejectOnce),
        ],
        outcome: None,
    }
}

/// Tab walks the prompt, the waiting row's remove, the pending permission's
/// buttons (reject first, `agents-zone-attention` decision 4) and the stop
/// button, and wraps; with a held row and no turn, the prompt, send again
/// and discard.
#[test]
fn tab_walks_the_prompt_the_row_the_permissions_and_stop() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("hi")), working(), slot(waiting()), added(2, permission_allow_first())]);
    let prompt = f.prompt_handle();
    let remove = f.row_stops();
    assert_eq!(remove.len(), 1);
    let (allow, reject) = f.view.read_with(f.cx, |view, _| {
        let handle = |option: &str| view.permission_handle(EntryId(2), option).cloned().expect("pending");
        (handle("allow-once"), handle("reject-once"))
    });
    let stop = f.stop_button().expect("a turn runs");
    assert_eq!(f.tabs(5), [remove[0].clone(), reject, allow, stop, prompt.clone()]);
    f.cx.simulate_keystrokes("shift-tab");
    assert_eq!(f.focused(), f.stop_button(), "shift-tab goes back");

    // The permission answered and the turn over: its buttons and the stop
    // button go, and the focus on stop returns to the prompt.
    f.feed(&[
        Event::Answered {
            id: EntryId(2),
            outcome: crate::agent::transcript::PermissionOutcome::Selected { option: "allow-once".into() },
        },
        ended(StopReason::Cancelled),
        slot(held()),
    ]);
    assert_eq!(f.focused(), Some(prompt.clone()), "the stop that had focus went");
    let row = f.row_stops();
    assert_eq!(row.len(), 2, "send again and discard");
    assert_eq!(f.tabs(3), [row[0].clone(), row[1].clone(), prompt]);
}

/// The focus line names each stop (task 6.7): the prompt, the waiting
/// row's remove, the permission's buttons by entry and option, stop; then
/// a held row's send again and discard.
#[test]
fn the_focus_line_names_each_stop() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("hi")), working(), slot(waiting()), added(2, permission())]);
    let mut names = Vec::new();
    for _ in 0..5 {
        let view = f.view.clone();
        names.push(f.cx.update(|window, cx| view.read(cx).focused_stop(window, cx)).unwrap_or_default());
        f.cx.simulate_keystrokes("tab");
    }
    assert_eq!(names, ["prompt", "queued:remove", "permission:2:reject-once", "permission:2:allow-once", "stop"]);
    f.focus_prompt();
    f.feed(&[
        Event::Answered {
            id: EntryId(2),
            outcome: crate::agent::transcript::PermissionOutcome::Selected { option: "allow-once".into() },
        },
        ended(StopReason::Cancelled),
        slot(held()),
    ]);
    let mut names = Vec::new();
    for _ in 0..3 {
        f.cx.simulate_keystrokes("tab");
        let view = f.view.clone();
        names.push(f.cx.update(|window, cx| view.read(cx).focused_stop(window, cx)).unwrap_or_default());
    }
    assert_eq!(names, ["queued:send-again", "queued:discard", "prompt"]);
}

/// `debug-pointer-hook` task 4.2: each stop word the focus line prints is
/// the name a pointer step presses that stop by: it parses as that stop
/// (`HitName::Agent(AgentHit::Stop(_))`), for the stops this zone's tab
/// walk reaches and for every kind of stop the line can name.
#[test]
fn every_focus_line_word_parses_as_its_stops_name() {
    use crate::pointer_hook::{AgentHit, AgentStop, FailureWord, HitName, ImagePart};
    let parses_as_a_stop = |word: &str| match word.parse::<HitName>() {
        Ok(HitName::Agent(AgentHit::Stop(stop))) => stop.to_string() == word,
        Ok(_) | Err(_) => false,
    };
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("hi")), working(), slot(waiting()), added(2, permission())]);
    for _ in 0..5 {
        let view = f.view.clone();
        let word = f.cx.update(|window, cx| view.read(cx).focused_stop(window, cx)).expect("a stop has focus");
        assert!(parses_as_a_stop(&word), "{word:?} isn't a stop's name");
        f.cx.simulate_keystrokes("tab");
    }
    let every = [
        AgentStop::Prompt,
        AgentStop::Continue,
        AgentStop::Conversations,
        AgentStop::New,
        AgentStop::QueuedSendNow,
        AgentStop::QueuedRemove,
        AgentStop::QueuedSendAgain,
        AgentStop::QueuedDiscard,
        AgentStop::Login("agent-login".into()),
        AgentStop::LoginGroup,
        AgentStop::LoginSubmit,
        AgentStop::LoginCancel,
        AgentStop::Permission(2, "allow-once".into()),
        AgentStop::Failure(3, FailureWord::Retry),
        AgentStop::Failure(3, FailureWord::NewConversation),
        AgentStop::Ask(1, 2, "allow-once".into()),
        AgentStop::PermissionInput(2, 0),
        AgentStop::AskInput(1, 2, 0),
        AgentStop::ConversationMenu,
        AgentStop::TasksMenu,
        AgentStop::Git,
        AgentStop::Sheet,
        AgentStop::SheetClose,
        AgentStop::ImageView(None),
        AgentStop::ImageView(Some(ImagePart::Previous)),
        AgentStop::ImageView(Some(ImagePart::Close)),
        AgentStop::Attachment(1, 0),
        AgentStop::Stop,
    ];
    for stop in every {
        assert!(parses_as_a_stop(&stop.to_string()), "{stop} isn't a stop's name");
    }
}

/// Enter during a turn with the slot empty sends (the server queues it);
/// with the slot taken it keeps the text with the reason.
#[test]
fn enter_during_a_turn_queues_and_with_the_slot_taken_keeps_the_text() {
    let mut f = Fixture::new();
    f.feed(&[ready(), working()]);
    f.cx.simulate_input("next");
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.calls(), [Call::Prompt("next".into())]);
    f.zone.sink.reply(1, Ok(()));
    f.feed(&[slot(waiting())]);
    assert_eq!(f.draft(), "", "the taken prompt left the input");
    assert_eq!(f.queued(), Some(Queued::waiting("next")));

    f.cx.simulate_input("third");
    f.cx.simulate_keystrokes("enter");
    assert!(f.calls().is_empty(), "the slot is taken");
    assert_eq!(f.draft(), "third");
    assert_eq!(f.reason().as_ref().map(SharedString::as_ref), Some(crate::agent::model::ALREADY_QUEUED));
}

/// Issue #337: the core sends a prompt's `turn=working` before its answer,
/// so a person who saw the turn start may type the next prompt, and press
/// enter, before the last one is answered. One prompt goes at a time, so
/// what was typed and attached since stays in the input when the answer
/// takes the sent prompt out of it, and goes then by itself (OpenSpec
/// change `agents-enter-while-sending`).
#[test]
fn what_is_entered_before_a_prompts_answer_goes_when_the_answer_comes() {
    use crate::agent::model::Draft;
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    let attach = |f: &mut Fixture, name: &'static str| {
        f.zone.agent.update(f.cx, |agent, cx| agent.attach_draft(Draft::link(name), name, cx));
        f.settle();
    };
    attach(&mut f, "sent.rs");
    f.cx.simulate_input("two");
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.calls().len(), 1, "sent");
    f.feed(&[working()]);
    f.cx.simulate_input("three");
    attach(&mut f, "next.rs");
    f.cx.simulate_keystrokes("enter");
    assert!(f.calls().is_empty(), "the last prompt isn't answered yet");

    f.zone.sink.reply(1, Ok(()));
    f.settle();
    assert_eq!(f.draft(), "three", "only the prompt taken left the input");
    let attached: Vec<String> = f.view.read_with(f.cx, |view, cx| {
        view.prompt.read(cx).attachments().iter().map(|item| item.name.to_string()).collect()
    });
    assert_eq!(attached, ["next.rs"]);
    let calls = f.calls();
    assert!(matches!(calls.as_slice(), [Call::PromptWith(text, parts)] if text == "three" && parts.len() == 1), "{calls:?}");
    f.zone.sink.reply(2, Ok(()));
    f.settle();
    assert_eq!(f.draft(), "");
}

/// `agents-prompt-context` 6.1: the draft's items show in the prompt
/// input's row; backspace at the very start removes the last one and
/// leaves the text, while backspace after text deletes a character and
/// leaves the draft; Clear Attachments removes them all.
#[test]
fn backspace_at_the_start_takes_the_last_attachment_and_not_the_text() {
    use crate::agent::model::Draft;
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    f.zone.agent.update(f.cx, |agent, cx| {
        agent.attach_draft(Draft::link("a.rs"), "a.rs", cx);
        agent.attach_draft(Draft::link("b.rs"), "b.rs", cx);
    });
    f.settle();
    let names = |f: &mut Fixture| -> Vec<String> {
        f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).attachments().iter().map(|i| i.name.to_string()).collect())
    };
    assert_eq!(names(&mut f), ["a.rs", "b.rs"]);
    f.cx.simulate_input("x");
    f.cx.simulate_keystrokes("backspace");
    assert_eq!((f.draft(), names(&mut f).len()), (String::new(), 2), "the text's character went");
    f.cx.simulate_keystrokes("backspace");
    f.settle();
    assert_eq!(names(&mut f), ["a.rs"], "at the start: the last attachment");
    f.cx.simulate_input("y");
    f.cx.simulate_keystrokes("home backspace");
    f.settle();
    assert_eq!((f.draft(), names(&mut f)), ("y".to_string(), Vec::<String>::new()), "the text stays");
    f.zone.agent.update(f.cx, |agent, cx| agent.attach_draft(Draft::link("c.rs"), "c.rs", cx));
    f.cx.dispatch_action(crate::actions::AgentClearAttachments);
    f.settle();
    assert!(names(&mut f).is_empty());
}

/// `agents-prompt-images` 6.1: a paste with text puts the text in the
/// input, as before; a paste of an image alone attaches it, the input
/// unchanged; Paste Image attaches it too, and says on the notice line
/// when there is none. (GPUI makes no item of text and an image, so that
/// case is `paste_plan`'s tests'.)
#[test]
fn a_pasted_image_is_attached_and_pasted_text_is_typed() {
    use crate::agent::AttachNotice;
    use gpui::{ClipboardItem, ImageFormat};
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    let mut refused = f.cx.events::<AttachNotice, _>(&f.zone.agent);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.resize(64, 1);
    let names = |f: &mut Fixture| -> Vec<String> {
        f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).attachments().iter().map(|i| i.name.to_string()).collect())
    };
    // GPUI's name for the format isn't what decides: the bytes are a PNG.
    let image = || ClipboardItem::new_image(&gpui::Image::from_bytes(ImageFormat::Gif, png.clone()));
    f.cx.write_to_clipboard(ClipboardItem::new_string("typed".into()));
    f.cx.dispatch_action(brindle_ui::TextInputPaste);
    f.settle();
    assert_eq!((f.draft(), names(&mut f)), ("typed".to_string(), Vec::<String>::new()));
    f.cx.write_to_clipboard(image());
    f.cx.dispatch_action(brindle_ui::TextInputPaste);
    f.settle();
    assert_eq!((f.draft(), names(&mut f)), ("typed".to_string(), vec!["pasted image".to_string()]));
    let detail = f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).attachments()[0].detail.clone());
    assert_eq!(detail.as_ref().map(SharedString::as_ref), Some("PNG · 64 bytes"));
    f.cx.dispatch_action(crate::actions::AgentPasteImage);
    f.settle();
    assert_eq!((f.draft(), names(&mut f).len()), ("typed".to_string(), 2), "Paste Image takes the image");
    f.cx.write_to_clipboard(ClipboardItem::new_string("no image".into()));
    f.cx.dispatch_action(crate::actions::AgentPasteImage);
    f.settle();
    let said: Vec<AttachNotice> = std::iter::from_fn(|| refused.try_recv().ok()).collect();
    assert_eq!(said, [AttachNotice("the clipboard holds no image".into())]);
    assert_eq!(names(&mut f).len(), 2);
}

/// With no turn running, a held prompt doesn't block a new one: enter
/// sends it and the held one stays.
#[test]
fn enter_beside_a_held_prompt_with_no_turn_sends() {
    let mut f = Fixture::new();
    f.feed(&[ready(), working(), slot(waiting()), ended(StopReason::Cancelled), slot(held())]);
    f.cx.simulate_input("another");
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.calls(), [Call::Prompt("another".into())]);
    assert!(matches!(f.queued(), Some(Queued::Held { .. })));
}

/// Enter while an input method composes sends nothing.
#[test]
fn enter_while_composing_sends_nothing() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    f.cx.simulate_input("ab");
    let area = f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).area().clone());
    f.cx.update(|window, cx| area.update(cx, |area, cx| area.replace_and_mark_text_in_range(None, "e", None, window, cx)));
    f.cx.simulate_keystrokes("enter");
    assert!(f.calls().is_empty());
    // `agent_submit` sees the composition too.
    f.cx.dispatch_action(AgentSubmit);
    assert!(f.calls().is_empty());
}

/// OpenSpec change `agents-stop-own-turn`, decision 6: escape held for
/// three seconds is one stop, whether or not the platform marks its repeats
/// (X11 doesn't). Let go and pressed again, or the stop button clicked, it
/// is another.
#[test]
fn escape_held_down_stops_once() {
    use crate::agent::transcript::AgentTurn;
    for marked in [true, false] {
        let mut f = Fixture::new();
        f.feed(&[ready(), Event::AgentTurn { state: AgentTurn::Running }]);
        f.key_down("escape", false);
        assert_eq!(f.calls(), [Call::Cancel]);
        f.feed(&[Event::AgentTurn { state: AgentTurn::Stopping }]);
        f.cx.executor().advance_clock(Duration::from_millis(500));
        for _ in 0..90 {
            f.key_down("escape", marked);
            f.cx.executor().advance_clock(Duration::from_millis(33));
        }
        assert!(f.calls().is_empty(), "marked: {marked}");
        f.key_up("escape");
        f.key_down("escape", false);
        assert_eq!(f.calls(), [Call::Cancel], "a press of its own");
    }
}

/// Escape stops the running turn, from the prompt (its stop) and from a
/// permission button (the zone's); with no turn it sends nothing.
#[test]
fn escape_cancels_the_turn() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    f.cx.simulate_keystrokes("escape");
    f.key_up("escape");
    assert!(f.calls().is_empty(), "no turn to stop");
    f.feed(&[working(), added(1, permission())]);
    f.cx.simulate_keystrokes("escape");
    f.key_up("escape");
    assert_eq!(f.calls(), [Call::Cancel]);
    let allow = f.view.read_with(f.cx, |view, _| view.permission_handle(EntryId(1), "allow-once").cloned()).unwrap();
    f.focus(&allow);
    f.cx.simulate_keystrokes("escape");
    assert_eq!(f.calls(), [Call::Cancel]);
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.calls(), [Call::Answer(1, Some("allow-once".into()))], "enter on a permission button answers it");
}

/// After the session ends, send again is unavailable and discard clears
/// the row here, sending nothing; focus on discard returns to the prompt.
#[test]
fn after_an_exit_send_again_is_unavailable_and_discard_clears_the_row() {
    let mut f = Fixture::new();
    f.feed(&[ready(), working(), slot(waiting()), ended(StopReason::Cancelled), slot(held())]);
    assert_eq!(f.row_stops().len(), 2);
    f.feed(&[Event::Agent { state: AgentState::Exited { code: Some(1), stderr: "bye".into() } }]);
    f.zone.sink.exited(Some(1));
    f.settle();
    let Some(Queued::Held { resend: UiResend::Unavailable(why), .. }) = f.queued() else { panic!("held") };
    assert_eq!(why.as_ref(), "the agent has exited");
    let row = f.row_stops();
    assert_eq!(row.len(), 1, "discard only");
    f.focus(&row[0]);
    f.cx.simulate_keystrokes("space");
    f.settle();
    assert_eq!(f.queued(), None);
    assert!(f.calls().is_empty(), "nothing goes to an ended session");
    assert_eq!(f.focused(), Some(f.prompt_handle()), "the discard button went, and its focus with it");
    // The alert says it exited.
    assert!(f.cx.debug_bounds("agent-alert").is_some());
}

/// A refused spawn with a Windows batch file's hint shows its `cmd /c`
/// form on a monospace line of its own; the reconnecting banner shows
/// while the link is down.
#[test]
fn the_alert_shows_a_batch_files_form_and_the_banner_the_reconnect() {
    let mut f = Fixture::new();
    assert!(f.cx.debug_bounds("agent-alert-mono").is_none());
    let failure = crate::agent::model::StartFailure::Refused {
        command: "npx".into(),
        cause: "npx is a batch file: run it as `cmd /c npx agent`".into(),
    };
    f.zone.sink.failed(&anyhow::Error::new(failure));
    f.settle();
    assert!(f.cx.debug_bounds("agent-alert-mono").is_some());

    let mut g = Fixture::new();
    g.feed(&[ready()]);
    g.zone.sink.link_down();
    g.settle();
    assert!(g.cx.debug_bounds("agent-banner").is_some());
}

/// The slot changing never touches the draft.
#[test]
fn the_draft_is_unchanged_when_a_prompt_becomes_held() {
    let mut f = Fixture::new();
    f.feed(&[ready(), working(), slot(waiting())]);
    f.cx.simulate_input("typing");
    f.feed(&[ended(StopReason::MaxTokens), slot(Slot::held("next", HoldReason::Stopped { stop: StopReason::MaxTokens }))]);
    assert_eq!(f.draft(), "typing");
    assert!(matches!(f.queued(), Some(Queued::Held { .. })));
}

/// `agents-prompt-ghost-text-send-now`: a waiting message's row offers
/// `Send now` while a turn runs and the server takes it, the tooltip says
/// what it will do, a press asks the core once, and the slot's own events
/// move the row on to `Sending…`.
#[test]
fn send_now_on_a_queued_message_asks_the_core_once() {
    let mut f = Fixture::new();
    f.zone.send_nows.set(true);
    f.feed(&[ready(), added(1, user("go")), working(), slot(waiting())]);
    f.feed(&[slot(waiting())]);
    let Some(Queued::Waiting { send_now: Some(tip), .. }) = f.queued() else { panic!("{:?}", f.queued()) };
    assert_eq!(tip.as_ref(), "Stop the turn, then send", "an agent that doesn't steer");
    let button = f.cx.debug_bounds("prompt-queue-send-now").expect("the button");
    let remove = f.cx.debug_bounds("prompt-queue-remove").expect("the remove button");
    assert!(button.right() <= remove.left(), "before remove: {button:?} {remove:?}");
    f.cx.simulate_click(button.center(), Modifiers::none());
    f.settle();
    assert_eq!(f.calls(), [Call::SendNow]);
    // The request is out: the button goes, and a second press does nothing.
    assert!(f.cx.debug_bounds("prompt-queue-send-now").is_none(), "the button goes at the press");
    f.cx.dispatch_action(AgentSendNow);
    f.settle();
    assert_eq!(f.calls(), []);
    // The core's answer, then the slot's own word: stopping the turn.
    f.zone.sink.reply(1, Ok(()));
    f.feed(&[slot(Slot::Sending { text: "next".into(), attachments: Vec::new(), how: crate::agent::transcript::SendingHow::Stopping })]);
    let Some(Queued::Sending { remove, .. }) = f.queued() else { panic!("{:?}", f.queued()) };
    assert_eq!(remove.as_deref(), Some("Remove queued prompt"), "a stopped turn's message can be taken back");
    assert_eq!(f.queued().map(|row| row.label()).as_deref(), Some("Sending…"));
    assert!(f.cx.debug_bounds("prompt-queue-send-now").is_none(), "none on a sending row");
    // Given to a turn that runs on, it can't be taken back.
    f.feed(&[slot(Slot::Sending { text: "next".into(), attachments: Vec::new(), how: crate::agent::transcript::SendingHow::Steering })]);
    let Some(Queued::Sending { remove, .. }) = f.queued() else { panic!("{:?}", f.queued()) };
    assert_eq!(remove, None, "with the agent while its turn runs");
    assert!(f.cx.debug_bounds("prompt-queue-remove").is_none());
}

/// Spec "A held row the agent may have": every reason but one reads `not
/// sent`; a message the agent may have received doesn't, since that is the
/// row the person sends it again from.
#[test]
fn a_held_row_says_not_sent_only_when_it_wasnt() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), working(), slot(Slot::held("next", HoldReason::Unconfirmed))]);
    let label = |f: &mut Fixture| f.queued().map(|row| row.label().to_string());
    assert_eq!(label(&mut f).as_deref(), Some("the agent may have received it"));
    for reason in [HoldReason::Cancelled, HoldReason::Failed, HoldReason::AgentStopped, HoldReason::OutputLost, HoldReason::LoginRequired] {
        f.feed(&[slot(Slot::held("next", reason.clone()))]);
        let says = label(&mut f).expect("a row");
        assert!(says.starts_with("not sent · "), "{reason:?}: {says}");
    }
}

/// An older server that doesn't take the request has no button, and the
/// action asks it nothing (`agent::tests` has what it says).
#[test]
fn an_older_server_offers_no_send_now() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), working(), slot(waiting())]);
    assert!(matches!(f.queued(), Some(Queued::Waiting { send_now: None, .. })), "{:?}", f.queued());
    assert!(f.cx.debug_bounds("prompt-queue-send-now").is_none());
    f.cx.dispatch_action(AgentSendNow);
    f.settle();
    assert_eq!(f.calls(), []);
}

/// The palette's actions: remove and send again act on the slot, the copy
/// actions put text on the clipboard, toggle opens the thoughts.
#[test]
fn the_zones_actions_act_on_the_agent() {
    let mut f = Fixture::new();
    f.feed(&[
        ready(),
        added(1, user("hi")),
        added(2, Entry::Thought { text: "hmm".into() }),
        added(3, crate::agent::test_support::agent("Hello!")),
        ended(StopReason::Cancelled),
        slot(held()),
    ]);
    f.cx.dispatch_action(CopyLastAgentMessage);
    assert_eq!(f.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("Hello!"));
    f.cx.dispatch_action(CopyQueuedPrompt);
    assert_eq!(f.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("next"));
    f.cx.dispatch_action(AgentResend);
    f.cx.dispatch_action(AgentUnqueue);
    assert_eq!(f.calls(), [Call::Resend, Call::Unqueue]);
    let open = |f: &mut Fixture| {
        f.zone.agent.read_with(f.cx, |agent, _| {
            agent.model().blocks().iter().any(|b| matches!(b.body, BlockBody::Thought { open: true, .. }))
        })
    };
    assert!(!open(&mut f));
    f.cx.dispatch_action(ToggleAgentThoughts);
    assert!(open(&mut f));
    // A finished call's sheet opens on Previous Tool Call.
    let mut tool = crate::agent::transcript::Entry::tool(
        "c1".into(),
        "Run".into(),
        crate::agent::transcript::ToolKind::Execute,
        crate::agent::transcript::ToolStatus::Completed,
    );
    if let crate::agent::transcript::Entry::Tool { input, .. } = &mut tool {
        *input = Some("ls".into());
    }
    f.feed(&[added(4, tool)]);
    let row = |f: &mut Fixture| {
        f.zone.agent.read_with(f.cx, |agent, _| {
            agent.model().blocks().iter().find_map(|b| match &b.body {
                BlockBody::Tool { state, .. } => Some(*state),
                _ => None,
            })
        })
    };
    assert_eq!(row(&mut f), Some(crate::agent::tool::RowState::Closed));
    f.cx.dispatch_action(crate::actions::AgentPreviousToolCall);
    let sheet = f.zone.agent.read_with(f.cx, |agent, _| agent.model().sheet());
    assert_eq!(sheet, ZoneSheet::Tool { entry: EntryId(4) });
    f.settle();
    f.cx.simulate_keystrokes("escape");
    f.settle();
    f.cx.dispatch_action(AgentScrollToBottom);
    assert_eq!(f.view.read_with(f.cx, |view, cx| view.scroller.read(cx).follow()), brindle_ui::Follow::AtEnd);
}

/// Typing into the prompt input marks a `done` as seen; a draft the agent
/// sets doesn't.
#[test]
fn typing_marks_done_as_seen() {
    let mut f = Fixture::new();
    f.feed(&[ready(), working(), ended(StopReason::EndTurn)]);
    let status = |f: &mut Fixture| f.zone.agent.read_with(f.cx, |agent, _| agent.status());
    assert_eq!(status(&mut f), Some(brindle_term_core::status::State::Done));
    f.cx.simulate_input("x");
    assert_eq!(status(&mut f), None);
}

/// 5.1: the view draws from the model alone. While another thread holds
/// the shared fold's lock, a frame is drawn; were `render` to take the
/// lock, the frame would wait for it and the holder would time out.
#[test]
fn render_takes_no_lock() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("hi")), added(2, crate::agent::test_support::agent("Hello!")), working()]);
    let shared = f.zone.shared.clone();
    let (locked_tx, locked_rx) = std::sync::mpsc::channel();
    let (drawn_tx, drawn_rx) = std::sync::mpsc::channel::<()>();
    let holder = std::thread::spawn(move || {
        let _guard = shared.lock();
        locked_tx.send(()).unwrap();
        // Bounds a failing run: a render that waited on the lock gets it
        // only after this gives up.
        drawn_rx.recv_timeout(Duration::from_secs(10)).is_ok()
    });
    locked_rx.recv().unwrap();
    let view = f.view.clone();
    f.cx.update(|window, cx| {
        view.update(cx, |_, cx| cx.notify());
        window.draw(cx).clear(cx);
    });
    drawn_tx.send(()).unwrap();
    assert!(holder.join().unwrap(), "the frame was drawn while the lock was held");
    assert!(f.cx.debug_bounds("prompt-area").is_some());
}

/// 5.3: the profile's font size, else the terminal size in effect; the
/// drawn prompt grows with it.
#[test]
fn set_profile_changes_the_text_size() {
    let f = Fixture::new();
    let configured = f.cx.update(|_, cx| Settings::get(cx).font_size(None));
    assert_eq!(f.view.read_with(f.cx, |view, cx| view.font_size(cx)), configured);
    let before = f.cx.debug_bounds("prompt-area").expect("drawn").size.height;
    let view = f.view.clone();
    let big = configured + gpui::px(12.0);
    f.cx.update(|_, cx| view.update(cx, |view, cx| view.set_profile(Theme::default(), Some(f32::from(big)), cx)));
    f.cx.run_until_parked();
    assert_eq!(f.view.read_with(f.cx, |view, cx| view.font_size(cx)), big);
    let after = f.cx.debug_bounds("prompt-area").expect("drawn").size.height;
    assert!(after > before, "the prompt is drawn larger: {before:?} then {after:?}");
    f.cx.update(|_, cx| view.update(cx, |view, cx| view.set_profile(Theme::default(), None, cx)));
    assert_eq!(f.view.read_with(f.cx, |view, cx| view.font_size(cx)), configured);
}

/// `agents-fast-start` decision 8: a spawned zone shows its steps after the
/// conversation, one more as each is reached, and none once the agent is
/// ready; its profile's options sit under the input as pending items until
/// the agent's own arrive.
#[test]
fn the_startup_block_shows_the_steps_and_goes_when_the_agent_is_ready() {
    use brindle_remote_protocol::client::{StartingOption, StartingValue};
    let mut app = app();
    let options = [StartingOption { option: "mode".into(), value: StartingValue::Text { text: "plan".into() } }];
    let zone = Zone::spawned(&options, &mut app);
    let mut f = Fixture::over(zone, app);
    let tail = |f: &mut Fixture| f.zone.agent.read_with(f.cx, |agent, _| agent.model().tail_now().len());
    let counts = |f: &mut Fixture| {
        f.view.read_with(f.cx, |view, cx| (view.scroller.read(cx).item_count(), view.agent.read(cx).model().item_count()))
    };
    assert_eq!(counts(&mut f), (1, 1), "connecting");
    assert_eq!(tail(&mut f), 1, "connecting");
    assert!(f.cx.debug_bounds("agent-startup").is_some(), "the row is drawn");
    let pending = f.zone.agent.read_with(f.cx, |agent, _| agent.model().pending_options().len());
    assert_eq!(pending, 1);
    f.zone.sink.running();
    f.feed(&[Event::Agent { state: AgentState::starting() }]);
    assert_eq!(tail(&mut f), 2, "connected, starting the agent");
    assert_eq!(counts(&mut f), (2, 2));
    f.feed(&[Event::Agent { state: AgentState::starting_in(crate::agent::transcript::StartStage::Opening) }]);
    assert_eq!(tail(&mut f), 3);
    f.feed(&[ready()]);
    assert_eq!(tail(&mut f), 0, "none once ready");
    assert_eq!(counts(&mut f), (0, 0), "the list follows");
}

#[test]
fn the_prompt_state_follows_the_model() {
    let model = ChatModel::new("Fake", None);
    let state = prompt_state(&model, &Offer::None(NoOffer::NotEnded), wall_now());
    // Connecting takes a prompt, which the server queues (`agents-fast-start`).
    assert_eq!((state.status, state.queued.clone(), state.action(), state.reason.clone()), (UiStatus::Ready, None, None, None));
    assert_eq!(bubble_part(0, true), BubblePart::Whole);
    assert_eq!(bubble_part(0, false), BubblePart::First);
    assert_eq!(bubble_part(1, false), BubblePart::Middle);
    assert_eq!(bubble_part(2, true), BubblePart::Last);
    assert_eq!(queued_of(&QueueRow::Waiting { text: "a".into(), attachments: 0 }, None, None), Some(Queued::waiting("a")));
    let counted = queued_of(&QueueRow::Waiting { text: "next".into(), attachments: 2 }, None, None);
    assert_eq!(counted, Some(Queued::waiting("next · 2 attachments")));
    let until = queued_of(&QueueRow::Waiting { text: "next".into(), attachments: 0 }, Some(model::QUEUED_UNTIL_ANSWERED), None);
    assert_eq!(until.map(|row| row.label()), Some("queued · until the question is answered".into()));
    // The draft's items, keyed by their draft keys (agents-prompt-context
    // 6.1): a text with its size, a link with its path, an image with its
    // type and size and its picture once it is built (agents-prompt-images).
    let mut model = ChatModel::new("Fake", None);
    model.attach(Draft::text("cargo test", &"x".repeat(2150))).unwrap();
    model.attach(Draft::link("src/main.rs")).unwrap();
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.resize(2150, 0);
    model.attach(Draft::image("shot.png", png.clone()).unwrap()).unwrap();
    let picture = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, png));
    let items = attachment_items(model.attachments(), |_| None);
    let shown: Vec<(&str, Icon, &str, Option<&str>)> =
        items.iter().map(|i| (i.key.as_ref(), i.icon, i.name.as_ref(), i.detail.as_ref().map(|d| d.as_ref()))).collect();
    assert_eq!(
        shown,
        [
            ("1", Icon::Terminal, "cargo test", Some("2.1 KiB")),
            ("2", Icon::FileText, "main.rs", Some("src/main.rs")),
            ("3", Icon::Image, "shot.png", Some("PNG · 2.1 KiB")),
        ]
    );
    assert!(items.iter().all(|item| item.picture.is_none()), "none built yet");
    let items = attachment_items(model.attachments(), |_| Some(picture.clone()));
    let pictured: Vec<bool> = items.iter().map(|item| item.picture.is_some()).collect();
    assert_eq!(pictured, [false, false, true], "only an image has one");
    assert_eq!(draft_key_of("2"), Some(DraftKey(2)));
    assert_eq!(draft_key_of("x"), None);
}

/// `agents-zone-review-fixes` decision 5: a review row shows the shield
/// and its words, and opens to its report; a command of several lines
/// opens to its whole text.
#[test]
fn a_review_row_shows_the_shield_and_its_words() {
    use crate::agent::transcript::{ToolItem, ToolKind, ToolStatus};
    assert_eq!(crate::agent::tool::tool_icon(ToolKind::Think, true), Icon::ShieldCheck);
    assert_eq!(crate::agent::tool::tool_icon(ToolKind::Think, false), Icon::Brain);
    let mut f = Fixture::new();
    let mut review = Entry::tool("g1".into(), "Guardian Review".into(), ToolKind::Think, ToolStatus::Completed);
    if let Entry::Tool { content, result, .. } = &mut review {
        content.push(ToolItem::Text { text: "Status: Approved\nRisk: low".into(), cut: false });
        *result = Some(r#"{"review": {"status": "approved", "riskLevel": "low"}}"#.into());
    }
    f.feed(&[ready(), added(1, user("go")), added(2, review)]);
    let row = f.zone.agent.read_with(f.cx, |agent, _| {
        agent.model().blocks().iter().find_map(|b| match &b.body {
            BlockBody::Tool { summary, review, state, .. } => Some((summary.clone(), *review, *state)),
            _ => None,
        })
    });
    assert_eq!(row, Some((Some("approved \u{b7} risk low".into()), true, crate::agent::tool::RowState::Closed)));
    assert!(f.cx.debug_bounds("trace-description").is_some(), "its words drawn");
    assert!(f.cx.debug_bounds("code-block-label").is_none(), "closed");
    f.cx.dispatch_action(crate::actions::AgentPreviousToolCall);
    f.settle();
    assert!(f.cx.debug_bounds("code-block-label").is_some(), "its report, in a code block in its sheet");

    let mut f = Fixture::new();
    let command = Entry::tool("c1".into(), "pwsh -Command \"@'\n# Cycles\n'@\"".into(), ToolKind::Execute, ToolStatus::InProgress);
    f.feed(&[ready(), added(1, user("go")), added(2, command)]);
    let title = f.cx.debug_bounds("trace-title").expect("drawn");
    let status = f.cx.debug_bounds("trace-line").expect("drawn");
    assert!(title.size.height <= status.size.height * 2., "one line: {title:?} beside {status:?}");
    f.cx.dispatch_action(crate::actions::AgentPreviousToolCall);
    f.settle();
    assert!(f.cx.debug_bounds("code-block-label").is_some(), "the whole command");
}

// `agents-session-recovery` 5.1: the Continue conversation button.

fn conversation(continuation: Continuation) -> Event {
    let conversation = Conversation {
        id: "sess-1".into(),
        cwd: "/home/u/src".into(),
        continuation,
        title: None,
        usage: None,
        retitle: false,
        fork: false,
        details: Default::default(),
    };
    Event::Conversation { conversation }
}

fn exited() -> Event {
    Event::Agent { state: AgentState::Exited { code: Some(1), stderr: "boom".into() } }
}

/// A view of the `Fake` agent profile's zone (in a config that has it, or
/// not) whose agent ran one turn with a conversation `continuation`
/// offers, then exited.
fn ended_view(continuation: Continuation, config: Option<&str>) -> Fixture {
    let mut f = Fixture::with_config(config);
    f.feed(&[conversation(continuation), ready(), added(1, user("hi")), exited()]);
    f
}

fn action(f: &mut Fixture) -> Option<String> {
    f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).action().map(|label| label.to_string()))
}

fn reason_text(f: &mut Fixture) -> Option<String> {
    f.reason().map(|reason| reason.to_string())
}

fn action_stop(f: &mut Fixture) -> Option<FocusHandle> {
    f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).action_stop())
}

/// What the reason line shows for each offer: the button after the
/// exit's reason (or after a refused continue's words); no button and why
/// not for an ended agent that can't continue; a running or never-started
/// agent's own reason.
#[test]
fn the_reason_line_follows_the_offer() {
    use crate::agent::model::{DisabledWhy, StartFailure};
    let mut f = ended_view(Continuation::Resume, Some(FAKE_PROFILE));
    let text = |state: &PromptState| state.reason.as_ref().map(|r| r.to_string());
    let shown = |f: &mut Fixture, offer: Offer| f.zone.agent.read_with(f.cx, |agent, _| prompt_state(agent.model(), &offer, wall_now()));
    let state = shown(&mut f, Offer::Restart);
    assert_eq!(state.status, UiStatus::Disabled);
    assert_eq!((text(&state).as_deref(), state.action()), (Some(DisabledWhy::Exited.text()), Some(CONTINUE.into())));
    let all = [ZoneChoice::Continue, ZoneChoice::Conversations, ZoneChoice::New];
    assert_eq!(state.actions, all);
    for (why, says, actions) in [
        (NoOffer::NotOffered, "the agent can't continue conversations", &all[1..]),
        (NoOffer::NoConversation, "the agent never started a conversation", &all[1..]),
        (NoOffer::ProfileGone { name: "Fake".into() }, "the profile Fake is gone", &[][..]),
    ] {
        let state = shown(&mut f, Offer::None(why));
        assert_eq!((text(&state).as_deref(), state.actions.as_slice()), (Some(says), actions));
    }
    let mut g = Fixture::new();
    g.feed(&[ready()]);
    let state = shown(&mut g, Offer::None(NoOffer::NotEnded));
    assert_eq!((state.reason.clone(), state.action()), (None, None));
    let mut h = Fixture::new();
    h.zone.sink.failed(&anyhow::Error::new(StartFailure::NoServer("no helper".into())));
    h.settle();
    let state = shown(&mut h, Offer::None(NoOffer::NoConversation));
    assert_eq!(text(&state).as_deref(), Some(DisabledWhy::NotStarted.text()), "a never-started agent keeps its reason");
}

/// An exited agent that can continue shows the button, one Tab from the
/// prompt (`continue` on the focus line); enter on it sends the restart,
/// the button goes with its focus, and a refusal brings it back after the
/// refusal's words. `agent_continue` does the same.
#[test]
fn the_continue_button_and_agent_continue_restart_the_agent() {
    let mut f = ended_view(Continuation::Resume, Some(FAKE_PROFILE));
    assert_eq!(action(&mut f).as_deref(), Some(CONTINUE));
    let stop = action_stop(&mut f).expect("a stop");
    assert_eq!(f.tabs(1), [stop]);
    let view = f.view.clone();
    assert_eq!(f.cx.update(|window, cx| view.read(cx).focused_stop(window, cx)).as_deref(), Some("continue"));
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert!(matches!(f.calls().as_slice(), [Call::Restart(_)]));
    assert_eq!(action(&mut f), None, "starting, nothing to continue");
    assert_eq!(f.focused(), Some(f.prompt_handle()), "the button went, and its focus with it");

    let restart = f.zone.last_request();
    f.zone.sink.reply(restart, Err("session 7: the server is stopping; try again".into()));
    f.settle();
    assert_eq!(action(&mut f).as_deref(), Some(CONTINUE), "offered again");
    assert_eq!(reason_text(&mut f).as_deref(), Some("session 7: the server is stopping; try again"));
    f.cx.dispatch_action(AgentContinue);
    f.settle();
    assert!(matches!(f.calls().as_slice(), [Call::Restart(_)]));
}

/// No button where nothing can be continued: an agent that offered
/// neither load nor resume, and a profile gone from the config, which a
/// config change takes away from a zone already showing the button.
#[test]
fn no_continue_button_when_it_isnt_offered() {
    let mut f = ended_view(Continuation::Neither, Some(FAKE_PROFILE));
    // Conversations… and New conversation stay (`agents-session-list`).
    assert_eq!(action(&mut f).as_deref(), Some("Conversations…"));
    assert_eq!(reason_text(&mut f).as_deref(), Some("the agent can't continue conversations"));
    let stops = f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).action_stops());
    assert_eq!(f.tabs(1), [stops[0].clone()], "Tab finds Conversations…, not a continue");
    f.cx.dispatch_action(AgentContinue);
    assert!(f.calls().is_empty());

    let mut g = ended_view(Continuation::Resume, Some(FAKE_PROFILE));
    let stop = action_stop(&mut g).expect("offered");
    g.focus(&stop);
    let mut app = g.cx.clone();
    set_config("[[profiles]]\nname = \"Shell\"\n", &mut app);
    g.settle();
    assert_eq!(action(&mut g), None);
    assert_eq!(reason_text(&mut g).as_deref(), Some("the profile Fake is gone"));
    assert_eq!(g.focused(), Some(g.prompt_handle()), "the button's focus went back to the prompt");
}

/// The plan of a Linux host called `here`, as the dump's tests use.
fn linux(uri: &str) -> Plan {
    links::plan(uri, "here", false)
}

/// 4.3: a press acts only with the terminal's gesture (ctrl, not alt);
/// then http and https open, other schemes the terminal opens ask, and
/// refusals say why on the config line.
#[test]
fn a_link_press_acts_only_with_ctrl() {
    let ctrl = Modifiers::control();
    let ctrl_alt = Modifiers { control: true, alt: true, ..Modifiers::default() };
    let shift = Modifiers::shift();
    assert_eq!(link_press("https://example.com", &Modifiers::none(), linux), None, "a plain click does nothing");
    assert_eq!(link_press("https://example.com", &ctrl_alt, linux), None);
    assert_eq!(link_press("https://example.com", &shift, linux), None);
    assert_eq!(link_press("https://example.com", &ctrl, linux), Some(LinkAction::Open));
    assert_eq!(link_press("mailto:a@example.com", &ctrl, linux), Some(LinkAction::Confirm));
    assert_eq!(
        link_press("javascript:void", &ctrl, linux),
        Some(LinkAction::Refuse(links::Refusal::Scheme("javascript".into())))
    );
    assert_eq!(link_step("https://example.com", LinkAction::Open), LinkStep::Open);
    assert_eq!(link_step("mailto:a@example.com", LinkAction::Confirm), LinkStep::Confirm);
    assert_eq!(
        link_step("javascript:void", LinkAction::Refuse(links::Refusal::Scheme("javascript".into()))),
        LinkStep::Fail("couldn't open javascript:void: its scheme (javascript) isn't one Brindle opens".into())
    );
    assert_eq!(
        link_step("file://otherhost/share/x", LinkAction::Refuse(links::Refusal::OtherHost("otherhost".into()))),
        LinkStep::Fail("couldn't open file://otherhost/share/x: it names another host (otherhost)".into())
    );
}

/// 4.1: a message's parts are one bubble, so only its outer edges are
/// padded; every other block is padded on both.
#[test]
fn only_a_messages_outer_edges_are_padded() {
    use crate::agent::markdown::render;
    let part = |part: usize, last: bool| Block {
        entry: EntryId(1),
        part,
        start: 0,
        last,
        body: BlockBody::AgentPart { block: render("a").remove(0).block, continues: false },
        inset: Inset::None,
    };
    assert_eq!(item_padding(&part(0, true)), (true, true));
    assert_eq!(item_padding(&part(0, false)), (true, false));
    assert_eq!(item_padding(&part(1, false)), (false, false));
    assert_eq!(item_padding(&part(2, true)), (false, true));
    let user = Block { body: BlockBody::UserText { text: "a".into(), shown: UserShown::Whole, attached: Vec::new(), chips: Vec::new() }, ..part(1, false) };
    assert_eq!(item_padding(&user), (false, false));
    let notice = Block { body: BlockBody::Notice { level: NoticeLevel::Info, text: "n".into() }, ..part(1, false) };
    assert_eq!(item_padding(&notice), (true, true));
    // `agents-tool-steps`: a step group's summary is padded below only
    // while closed; an open group's steps by their insets alone.
    let steps = |open| BlockBody::Steps { title: "Took 2 steps".into(), description: None, tone: SummaryTone::Done, open, key: EntryId(1) };
    assert_eq!(item_padding(&Block { body: steps(false), ..part(0, true) }), (true, true));
    assert_eq!(item_padding(&Block { body: steps(true), ..part(0, true) }), (true, false));
    let step = Block { inset: Inset::Step { first: true, last: true }, ..notice };
    assert_eq!(item_padding(&step), (false, false));
}

/// `agents-markdown-long-blocks` decision 4: a part continuing a long table
/// has no space above it, one continuing a list the list's own gap, any
/// other later part a block's.
#[test]
fn a_continued_parts_gap_is_its_rows_or_items() {
    use crate::agent::markdown::render;
    let table: String = std::iter::once("| a |\n| - |\n".to_string()).chain((0..60).map(|n| format!("| {n} |\n"))).collect();
    let list: String = (0..60).map(|n| format!("- {n}\n")).collect();
    let source = format!("Before.\n\n{table}\n{list}");
    let blocks: Vec<Block> = render(&source)
        .into_iter()
        .enumerate()
        .map(|(part, rendered)| Block {
            entry: EntryId(1),
            part,
            start: rendered.range.start,
            last: false,
            body: BlockBody::AgentPart { block: rendered.block, continues: rendered.continues },
            inset: Inset::None,
        })
        .collect();
    let gaps: Vec<PartGap> = blocks.iter().map(part_gap).collect();
    assert_eq!(gaps, [PartGap::None, PartGap::Block, PartGap::None, PartGap::Block, PartGap::Item]);
    let user = Block { body: BlockBody::UserText { text: "a".into(), shown: UserShown::Whole, attached: Vec::new(), chips: Vec::new() }, ..blocks[1].clone() };
    assert_eq!(part_gap(&user), PartGap::Block);
}

/// The parts of a long table drawn one under the other: the second
/// part's first row starts where the first part's last row ends, as rows
/// inside a part do (no gap between grid rows).
#[test]
fn a_continued_part_sits_flush_under_the_one_before() {
    let mut f = Fixture::new();
    let table: String =
        std::iter::once("| a | b |\n| - | - |\n".to_string()).chain((0..51).map(|n| format!("| {n} | x |\n"))).collect();
    f.feed(&[ready(), added(1, crate::agent::test_support::agent(&table))]);
    let first = f.cx.debug_bounds("agent-part 1-0").expect("the first part is drawn");
    let second = f.cx.debug_bounds("agent-part 1-1").expect("the second part is drawn");
    assert!((second.top() - first.bottom()).abs() <= gpui::px(0.5), "a gap between the parts: {first:?} {second:?}");
    assert_eq!(first.left(), second.left());
    assert_eq!(first.size.width, second.size.width);
}

/// 4.1 and 4.2: an agent message's code block is drawn as one, its copy
/// button writes its text to the clipboard, and Copy Last Code Block
/// copies the last one; with no code it leaves the clipboard alone.
#[test]
fn code_blocks_copy_from_their_button_and_the_palette() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, crate::agent::test_support::agent("No code here."))]);
    f.cx.write_to_clipboard(ClipboardItem::new_string("before".into()));
    f.cx.dispatch_action(CopyLastCodeBlock);
    assert_eq!(f.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("before"), "untouched");
    f.feed(&[added(2, crate::agent::test_support::agent("Try:\n\n```rust\nfn a() {}\n```\n\n```\n  b\n```"))]);
    assert!(f.cx.debug_bounds("code-block-code").is_some(), "the code is drawn as a code block");
    f.cx.dispatch_action(CopyLastCodeBlock);
    assert_eq!(f.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("  b\n"));
    let copy = f.cx.debug_bounds("code-block-copy").expect("a copy button");
    f.cx.write_to_clipboard(ClipboardItem::new_string("before".into()));
    f.cx.simulate_click(copy.center(), Modifiers::none());
    let copied = f.cx.read_from_clipboard().and_then(|item| item.text());
    assert!(matches!(copied.as_deref(), Some("fn a() {}\n" | "  b\n")), "a block's text exactly: {copied:?}");
}

/// 4.3: a link that asks emits `ConfirmLink` with the prompt to give focus
/// back to, a refused one `LinkFailed` with the terminal's words, and a
/// press without ctrl neither.
#[test]
fn link_presses_ask_or_fail_through_events() {
    use std::cell::RefCell;
    use std::rc::Rc;
    let mut f = Fixture::new();
    let asked = Rc::new(RefCell::new(Vec::<(String, FocusHandle)>::new()));
    let failed = Rc::new(RefCell::new(Vec::<String>::new()));
    let view = f.view.clone();
    let _subscriptions = f.cx.update(|_, cx| {
        let (asked, failed) = (asked.clone(), failed.clone());
        [
            cx.subscribe(&view, move |_, confirm: &ConfirmLink, _| {
                asked.borrow_mut().push((confirm.uri.clone(), confirm.back.clone()));
            }),
            cx.subscribe(&view, move |_, LinkFailed(text): &LinkFailed, _| failed.borrow_mut().push(text.clone())),
        ]
    });
    let press = |f: &mut Fixture, target: &str, modifiers: Modifiers| {
        let view = f.view.clone();
        f.cx.update(|_, cx| view.update(cx, |view, cx| view.press_link(target, modifiers, cx)));
        f.cx.run_until_parked();
    };
    press(&mut f, "mailto:dev@example.com", Modifiers::none());
    press(&mut f, "javascript:void", Modifiers::none());
    assert!(asked.borrow().is_empty() && failed.borrow().is_empty(), "a plain click does nothing");
    press(&mut f, "mailto:dev@example.com", Modifiers::control());
    let prompt = f.prompt_handle();
    assert_eq!(asked.borrow().iter().map(|(uri, back)| (uri.as_str(), back == &prompt)).collect::<Vec<_>>(), [(
        "mailto:dev@example.com",
        true
    )]);
    press(&mut f, "javascript:void", Modifiers::control());
    assert_eq!(*failed.borrow(), ["couldn't open javascript:void: its scheme (javascript) isn't one Brindle opens"]);
}

// OpenSpec change `agents-login`, task 7.2.

fn login_methods() -> Vec<crate::agent::transcript::LoginMethod> {
    use crate::agent::transcript::{LoginKind, LoginMethod};
    vec![
        LoginMethod { id: "google".into(), name: "Log in with Google".into(), description: None, kind: LoginKind::Agent },
        LoginMethod {
            id: "api-key".into(),
            name: "API Key".into(),
            description: Some("Use an API key".into()),
            kind: LoginKind::Agent,
        },
    ]
}

fn focused_name(f: &mut Fixture) -> String {
    let view = f.view.clone();
    f.cx.update(|window, cx| view.read(cx).focused_stop(window, cx)).unwrap_or_default()
}

/// The login questionnaire (G1 of `agents-ui-ai-elements`) arrives with
/// nothing chosen or focused; its group is one stop, named for its
/// focused row (`login:google`), and `Log in` is no stop until a method
/// is chosen; the arrows choose (`login:api-key`); tab goes on to `Log
/// in` (`login:submit`), and enter sends `AGENT_LOGIN` for the chosen
/// method; while it runs, Cancel login is the one stop (`login:cancel`)
/// and sends `AGENT_CANCEL`; once the agent is ready the row goes and
/// focus returns to the prompt.
#[test]
fn the_login_questionnaire_chooses_then_logs_in_and_cancel_login() {
    let mut f = Fixture::new();
    f.feed(&[Event::Agent { state: AgentState::LoginRequired { message: "log in".into(), methods: login_methods() } }]);
    let prompt = f.prompt_handle();
    assert_eq!(f.focused(), Some(prompt.clone()), "nothing is chosen for the user");
    let (group, submit) = f.view.read_with(f.cx, |view, _| view.login_handles());
    assert_eq!(f.tabs(2), [group.clone(), prompt.clone()], "Log in is no stop with nothing chosen");
    f.focus(&group);
    assert_eq!(focused_name(&mut f), "login:google");
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert!(f.calls().is_empty(), "nothing chosen, nothing sent");
    f.cx.simulate_keystrokes("down");
    f.settle();
    assert_eq!(f.view.read_with(f.cx, |view, _| view.login_choice().map(|id| id.to_string())).as_deref(), Some("api-key"));
    assert_eq!(focused_name(&mut f), "login:api-key");
    f.cx.simulate_keystrokes("up");
    f.settle();
    assert_eq!(focused_name(&mut f), "login:google", "the arrows wrap and choose");
    f.focus(&prompt);
    assert_eq!(f.tabs(3), [group.clone(), submit.clone(), prompt.clone()]);
    f.focus(&group);
    f.cx.simulate_keystrokes("tab");
    assert_eq!(focused_name(&mut f), "login:submit");
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.calls(), [Call::Login("google".into())]);
    f.zone.sink.reply(1, Ok(()));
    f.feed(&[Event::Agent { state: AgentState::LoggingIn { method: "google".into(), name: "Log in with Google".into() } }]);
    assert_eq!(f.focused(), Some(prompt.clone()), "the method that had focus went");
    let cancel = f.view.read_with(f.cx, |view, _| view.cancel_login_handle().clone());
    assert_eq!(f.tabs(2), [cancel.clone(), prompt.clone()]);
    f.focus(&cancel);
    assert_eq!(focused_name(&mut f), "login:cancel");
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.calls(), [Call::Cancel]);

    f.feed(&[Event::Agent { state: AgentState::starting() }, ready()]);
    assert_eq!(f.focused(), Some(prompt.clone()), "Cancel login went with the row");
    f.view.read_with(f.cx, |view, _| assert_eq!(view.login, crate::agent::model::LoginRow::None));

    // From the prompt by keys alone, as the e2e cases go: tab to the
    // group, space chooses its first method, tab to `Log in`, enter; once
    // the login runs, tab reaches Cancel login.
    f.feed(&[Event::Agent { state: AgentState::LoginRequired { message: "log in".into(), methods: login_methods() } }]);
    f.focus(&prompt);
    f.cx.simulate_keystrokes("tab space tab");
    assert_eq!(focused_name(&mut f), "login:submit");
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.calls(), [Call::Login("google".into())]);
    f.zone.sink.reply(2, Ok(()));
    f.feed(&[Event::Agent { state: AgentState::LoggingIn { method: "google".into(), name: "Log in with Google".into() } }]);
    f.cx.simulate_keystrokes("tab");
    assert_eq!(focused_name(&mut f), "login:cancel");
    f.feed(&[Event::Agent { state: AgentState::starting() }, ready()]);
    f.view.read_with(f.cx, |view, _| assert_eq!(view.login, crate::agent::model::LoginRow::None));
}

/// The row's words: its title while choosing and while one runs, and each
/// method's description with what a terminal login runs, or why it is
/// withheld.
#[test]
fn the_login_rows_words() {
    use crate::agent::login::{MethodOffer, TerminalLogin, Withheld};
    use crate::agent::model::{LoginRow, MethodChoice};
    let words = |text: Option<SharedString>| text.map(|text| text.to_string());
    assert_eq!(login_title(&LoginRow::None), None);
    let choose = LoginRow::Choose { message: "x".into(), methods: Vec::new() };
    assert_eq!(words(login_title(&choose)).as_deref(), Some("Log in to continue"));
    let running = LoginRow::Running { method: "g".into(), name: "Google".into(), terminal: false };
    assert_eq!(words(login_title(&running)).as_deref(), Some("Logging in with Google…"));
    let choice = |description: Option<&str>, offer| MethodChoice {
        id: "m".into(),
        name: "M".into(),
        description: description.map(|text| SharedString::from(text.to_string())),
        offer,
    };
    assert_eq!(method_description(&choice(None, MethodOffer::Agent)), None);
    assert_eq!(words(method_description(&choice(Some("Use `gh`"), MethodOffer::Agent))).as_deref(), Some("Use `gh`"));
    let plan = TerminalLogin {
        command: "agent".into(),
        args: vec!["--login".into()],
        appended: vec!["--login".into()],
        env: [("LOGIN_MODE".to_string(), "device".to_string())].into(),
        dropped: vec!["PATH".into()],
    };
    assert_eq!(
        words(method_description(&choice(Some("In a terminal"), MethodOffer::Terminal(plan)))).as_deref(),
        Some("In a terminal · Runs with --login; sets LOGIN_MODE=device; not applied: PATH")
    );
    let withheld = MethodOffer::Withheld(Withheld { why: "the login can't be run through `ssh`".into() });
    assert_eq!(words(method_description(&choice(None, withheld))).as_deref(), Some("the login can't be run through `ssh`"));
}

/// `windows-agent-login-withheld` (on every platform; the e2e case is
/// Windows's, where `npx` agents run through `cmd /c`): a zone of a profile
/// run through `cmd /c`, its command set from the profile as a spawn sets
/// it, shows the agent's terminal login method withheld, saying why, with
/// nothing of what it would run; tab from the prompt doesn't reach it, the
/// prompt stays disabled, no login zone is asked for and nothing is sent.
#[test]
fn a_login_through_cmd_c_is_withheld_and_never_a_stop() {
    use crate::agent::transcript::{LoginKind, LoginMethod};
    let config = "[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"cmd\"\nargs = [\"/c\", \"fake-acp\", \"--acp\"]\n";
    let mut f = Fixture::of_profile(config, "Fake");
    let asked = std::rc::Rc::new(std::cell::Cell::new(0));
    let counted = asked.clone();
    let agent = f.zone.agent.clone();
    let _login_zones = f.cx.update(|_, cx| cx.subscribe(&agent, move |_, _: &crate::agent::LoginZone, _| counted.set(counted.get() + 1)));
    let method = LoginMethod {
        id: "cli-login".into(),
        name: "Log in from the terminal".into(),
        description: None,
        kind: LoginKind::Terminal {
            args: vec!["login".into()],
            env: [("LOGIN_MODE".to_string(), "device".to_string()), ("PATH".to_string(), "/nowhere".to_string())].into(),
        },
    };
    f.feed(&[Event::Agent { state: AgentState::LoginRequired { message: "run fake login".into(), methods: vec![method] } }]);
    let dump = f.cx.update(|_, cx| {
        let agent = agent.read(cx);
        agent.model().wait_text(&agent.offer(cx), &links::plan_here, wall_now())
    });
    let logins: Vec<&str> = dump.lines().filter(|line| line.starts_with("--- login ")).collect();
    assert_eq!(
        logins.iter().filter(|line| line.starts_with("--- login choice ")).copied().collect::<Vec<_>>(),
        ["--- login choice method=\"cli-login\" kind=terminal \"Log in from the terminal\" withheld=\"the login can't be run through `cmd /c`\""],
        "the dump:\n{dump}"
    );
    assert!(!logins.iter().any(|line| line.contains(" args=")), "what it would run is shown: {logins:?}");
    assert!(dump.lines().any(|line| line.starts_with("--- prompt status=disabled")), "the dump:\n{dump}");

    f.cx.simulate_keystrokes("tab");
    f.settle();
    // The e2e case checked the stop isn't `login:cli-login`; a withheld-only
    // group taking focus is named `login:group`, so no login stop at all.
    let stop = focused_name(&mut f);
    assert!(!stop.starts_with("login:"), "a withheld method took focus: {stop}");
    let prompt = f.prompt_handle();
    assert_eq!(f.focused(), Some(prompt), "tab left the prompt: {stop}");
    assert_eq!(f.calls(), [], "a withheld method was sent");
    assert_eq!(asked.get(), 0, "a login zone was asked for");
    let reason = f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().prompt_status());
    assert!(matches!(reason, crate::agent::model::PromptStatus::Disabled(_)), "the prompt: {reason:?}");
}

/// An agent view in a zone's card, as `zone_view.rs` draws one: alone, or
/// as the first of a horizontal split's two zones.
struct SplitHost {
    view: Entity<AgentView>,
    split: bool,
}

impl Render for SplitHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let card = |id: usize, child: AnyElement| {
            brindle_ui::Card::new(("zone", id)).size_full().min_w_0().min_h_0().child(
                div().id(("agent-zone", id)).size_full().min_w_0().min_h_0().child(child),
            )
        };
        let zone = card(1, self.view.clone().into_any_element());
        let root = div().w(px(800.)).h(px(500.)).flex().flex_col();
        if !self.split {
            return root.child(zone);
        }
        let half = |child: AnyElement| div().flex_1().min_w_0().min_h_0().size_full().child(child);
        root.child(
            div()
                .flex()
                .flex_row()
                .gap(px(crate::zone_view::ZONE_GAP))
                .size_full()
                .min_w_0()
                .min_h_0()
                .child(half(zone.into_any_element()))
                .child(half(card(2, div().into_any_element()).into_any_element())),
        )
    }
}

/// The spec's "A reason after a split" in a view test: a disabled
/// agent zone's reason line reads across the zone at its full width and,
/// in the next frame, at half of it: at least as wide as `connecting`
/// (0.6em a character in gpui's test text system) and at most two of the
/// lines it takes at full width.
#[test]
fn the_connecting_line_reads_across_a_split_zone() {
    let mut app = app();
    let mut zone = Zone::new(None, &mut app);
    // A zone that is connecting takes a prompt and shows no reason
    // (`agents-fast-start`), so the line is the failed agent's.
    zone.feed(&[Event::Agent { state: AgentState::Failed { message: "x".into() } }]);
    let agent = zone.agent.clone();
    let (host, cx) = app.add_window_view(|window, cx| {
        let view = cx.new(|cx| AgentView::new(agent, Theme::default(), None, window, cx));
        SplitHost { view, split: false }
    });
    settle(cx);
    let view = host.read_with(cx, |host, _| host.view.clone());
    assert_eq!(
        view.read_with(cx, |view, cx| view.prompt.read(cx).reason().map(|reason| reason.to_string())).as_deref(),
        Some("the agent can't be used")
    );
    let size = f32::from(view.read_with(cx, |view, cx| view.font_size(cx)));
    let connecting = px("connecting".len() as f32 * 0.6 * 0.75 * size);
    let full = cx.debug_bounds("prompt-reason").expect("drawn");
    assert!(full.size.height < px(2. * 0.75 * size), "at full width the reason isn't one line: {full:?}");
    assert!(full.size.width >= connecting, "{full:?}");
    cx.update(|_, cx| {
        host.update(cx, |host, cx| {
            host.split = true;
            cx.notify();
        })
    });
    settle(cx);
    let half = cx.debug_bounds("prompt-reason").expect("drawn");
    assert!(half.right() < px(400.), "the reason isn't in the split's first zone: {half:?}");
    assert!(half.size.width >= connecting, "after the split: {half:?}");
    assert!(half.size.height <= full.size.height * 2., "after the split: {half:?}, at full width {full:?}");
}

/// OpenSpec change `agents-log-paging` task 5.5: a zone attached with a
/// page shows the Earlier row above its first block; scrolled into view it
/// asks for the page before the window, and while that is on its way, with
/// no agent working, the view wants the motion clock for the row's loader;
/// the page goes in front and the clock stops.
#[test]
fn the_earlier_row_fetches_in_view_and_spins_until_the_page_comes() {
    use crate::agent::transcript::{PAGE_BYTES, Transcript};
    let mut f = Fixture::new();
    let mut server = Transcript::new();
    let mut events = vec![ready(), added(1, user("go"))];
    for n in 0..40 {
        events.push(added(n + 2, Entry::agent(format!("{n} {}", "x".repeat(20 * 1024)))));
    }
    events.push(ended(StopReason::EndTurn));
    for event in &events {
        server.apply(event).unwrap();
    }
    f.zone.sink.replay(true);
    f.zone.sink.transcript(server.page(PAGE_BYTES).iter().map(Event::to_value).collect()).unwrap();
    f.zone.sink.replay(false);
    f.settle();
    let window = f.zone.shared.lock().transcript().window().expect("800 KiB is paged");
    let (from, count) = (window.from, window.earlier);
    let earlier = |f: &mut Fixture| f.view.read_with(f.cx, |view, _| view.earlier.clone());
    let running = |f: &mut Fixture| f.cx.update(|_, cx| Motion::running(cx));
    assert_eq!(earlier(&mut f), Earlier::Available { count });
    assert!(!running(&mut f));
    let fetches = |f: &mut Fixture| f.zone.take_calls().into_iter().filter(|call| matches!(call, Call::Fetch(..))).count();
    assert_eq!(fetches(&mut f), 0, "the row isn't in view at the end");

    // Paged up to the row, the zone asks for the page before the window.
    for _ in 0..40 {
        if matches!(earlier(&mut f), Earlier::Loading { .. }) {
            break;
        }
        f.view.update(f.cx, |view, cx| view.page(PageDirection::Up, cx));
        f.cx.run_until_parked();
    }
    assert!(matches!(earlier(&mut f), Earlier::Loading { .. }), "no fetch: {:?}", earlier(&mut f));
    let calls = f.zone.calls.borrow().clone();
    assert_eq!(calls.last(), Some(&Call::Fetch(from.0, PAGE_BYTES as u32)), "{calls:?}");
    let request = f.zone.last_request();
    assert!(running(&mut f), "the loader turns while the page is on its way");
    assert!(f.cx.debug_bounds("agent-earlier").is_some(), "the row is drawn");

    // The page, then its reply: in front, and the clock stops.
    let blocks = |f: &mut Fixture| f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().blocks().len());
    let before = blocks(&mut f);
    let fetched = server.fetch(from, PAGE_BYTES);
    f.zone.sink.page(request, fetched.events.iter().map(Event::to_value).collect(), Some(fetched.more)).unwrap();
    f.zone.sink.reply(request, Ok(()));
    f.settle();
    assert!(blocks(&mut f) > before, "the page went in front");
    assert!(matches!(earlier(&mut f), Earlier::Available { count: left } if left < count) || earlier(&mut f) == Earlier::None);
    assert!(!running(&mut f), "no agent works and nothing loads");
}

// OpenSpec change `agents-zone-focus-and-scroll`, task 9.1.

/// The link gesture flips with ctrl alone (alt cancels it, shift and the
/// rest don't touch it), and only a flip asks for a redraw.
#[test]
fn the_link_gesture_flips_on_ctrl_alone() {
    let ctrl = Modifiers::control();
    let ctrl_alt = Modifiers { control: true, alt: true, ..Modifiers::default() };
    let ctrl_shift = Modifiers { control: true, shift: true, ..Modifiers::default() };
    assert_eq!(link_gesture_flip(false, &ctrl), Some(true));
    assert_eq!(link_gesture_flip(true, &ctrl), None, "still held");
    assert_eq!(link_gesture_flip(true, &ctrl_shift), None, "shift added: no change");
    assert_eq!(link_gesture_flip(true, &Modifiers::none()), Some(false));
    assert_eq!(link_gesture_flip(false, &Modifiers::shift()), None);
    assert_eq!(link_gesture_flip(false, &ctrl_alt), None, "ctrl-alt isn't the gesture");
    assert_eq!(link_gesture_flip(true, &ctrl_alt), Some(false));
}

/// A shift press and release redraw nothing; ctrl's press and release
/// each redraw once.
#[test]
fn a_shift_press_doesnt_redraw_and_ctrl_does() {
    use std::cell::Cell;
    use std::rc::Rc;
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, crate::agent::test_support::agent("See <https://example.com>."))]);
    let notified = Rc::new(Cell::new(0));
    let view = f.view.clone();
    let _observed = f.cx.update(|_, cx| {
        let notified = notified.clone();
        cx.observe(&view, move |_, _| notified.set(notified.get() + 1))
    });
    let count = |modifiers: Modifiers, f: &mut Fixture| {
        notified.set(0);
        f.cx.simulate_modifiers_change(modifiers);
        f.settle();
        notified.get()
    };
    assert_eq!(count(Modifiers::shift(), &mut f), 0, "shift down");
    assert_eq!(count(Modifiers::none(), &mut f), 0, "shift up");
    assert_eq!(count(Modifiers::control(), &mut f), 1, "ctrl down");
    assert_eq!(count(Modifiers::none(), &mut f), 1, "ctrl up");
}

// OpenSpec change `agents-zone-focus-and-scroll`, task 7.1.

/// A turn running over twenty long agent messages, taller than the window.
fn long_turn(f: &mut Fixture) {
    let mut events = vec![ready(), added(1, user("go")), working()];
    for n in 0..20u64 {
        events.push(added(n + 2, crate::agent::test_support::agent(&format!("{n} {}", "word ".repeat(600)))));
    }
    f.feed(&events);
}

/// Where the last frame drew item `ix`, if it did, and the scroller's view.
fn drawn(f: &mut Fixture, ix: usize) -> (Option<gpui::Bounds<Pixels>>, gpui::Bounds<Pixels>) {
    let viewport = f.cx.debug_bounds("message-scroller").expect("the scroller is drawn");
    (f.view.read_with(f.cx, |view, cx| view.scroller.read(cx).item_bounds(ix)), viewport)
}

fn permission_block(f: &mut Fixture, entry: u64) -> usize {
    f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().permission_block(EntryId(entry))).expect("pending")
}

fn page_up(f: &mut Fixture) {
    f.view.update(f.cx, |view, cx| view.page(PageDirection::Up, cx));
    f.settle();
}

/// Focus goes back to the prompt when the focused permission's block left
/// the view, or the request is gone; it stays while any part shows.
#[test]
fn a_focused_permission_gives_back_only_out_of_view() {
    assert!(!gives_back(Some(5), &(3..8)));
    assert!(!gives_back(Some(3), &(3..8)), "the first in view");
    assert!(!gives_back(Some(7), &(3..8)), "the last in view");
    assert!(gives_back(Some(8), &(3..8)), "below");
    assert!(gives_back(Some(2), &(3..8)), "above");
    assert!(gives_back(Some(0), &(0..0)), "nothing in view");
    assert!(gives_back(None, &(3..8)), "no longer pending");
}

/// The spec's "Tab to a permission below the view": away from the end, a
/// request arrives below the view; Tab from the prompt focuses its first
/// button and brings the block wholly into view, and enter answers it.
#[test]
fn tab_to_a_permission_below_the_view_reveals_it_and_enter_answers_it() {
    let mut f = Fixture::new();
    long_turn(&mut f);
    for _ in 0..3 {
        page_up(&mut f);
    }
    f.feed(&[added(22, permission())]);
    let block = permission_block(&mut f, 22);
    assert_eq!(drawn(&mut f, block).0, None, "below the view");
    let reject = f.view.read_with(f.cx, |view, _| view.permission_handle(EntryId(22), "reject-once").cloned()).unwrap();
    f.cx.simulate_keystrokes("tab");
    f.settle();
    assert_eq!(f.focused(), Some(reject));
    let (bounds, viewport) = drawn(&mut f, block);
    let bounds = bounds.expect("revealed");
    assert!(
        bounds.top() >= viewport.top() - px(0.5) && bounds.bottom() <= viewport.bottom() + px(0.5),
        "{bounds:?} wholly in {viewport:?}"
    );
    f.calls();
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.calls(), [Call::Answer(22, Some("reject-once".into()))]);
}

/// The spec's "A permission already in view": Tab to it moves nothing.
#[test]
fn a_permission_in_view_is_not_scrolled_to() {
    let mut f = Fixture::new();
    long_turn(&mut f);
    f.feed(&[added(22, permission())]);
    let block = permission_block(&mut f, 22);
    let before = drawn(&mut f, block).0.expect("in view at the end");
    f.cx.simulate_keystrokes("tab");
    f.settle();
    assert_eq!(drawn(&mut f, block).0, Some(before));
    assert_eq!(f.view.read_with(f.cx, |view, cx| view.scroller.read(cx).follow()), brindle_ui::Follow::AtEnd);
}

/// The spec's "A focused permission scrolled out of view": focus goes back
/// to the prompt and the request stays pending.
#[test]
fn scrolling_a_focused_permission_out_of_view_gives_focus_to_the_prompt() {
    let mut f = Fixture::new();
    long_turn(&mut f);
    f.feed(&[added(22, permission())]);
    let block = permission_block(&mut f, 22);
    let prompt = f.prompt_handle();
    f.cx.simulate_keystrokes("tab");
    assert_ne!(f.focused(), Some(prompt.clone()), "on the permission");
    for _ in 0..3 {
        page_up(&mut f);
    }
    assert_eq!(drawn(&mut f, block).0, None, "out of view");
    assert_eq!(f.focused(), Some(prompt));
    assert!(!f.calls().iter().any(|call| matches!(call, Call::Answer(..))), "nothing answered");
    assert_eq!(permission_block(&mut f, 22), block, "still pending");
}

// OpenSpec change `agents-zone-focus-and-scroll`, task 6.1.

/// What an item's height depends on besides its text and the width: the
/// size and the two families, and nothing else.
#[test]
fn a_measure_differs_on_size_or_either_family_only() {
    let measure = Measure { size: px(14.), ui_family: "Inter".into(), code_family: "Mono".into() };
    assert_eq!(measure.clone(), Measure { size: px(14.), ui_family: "Inter".into(), code_family: "Mono".into() });
    assert_ne!(measure, Measure { size: px(15.), ..measure.clone() });
    assert_ne!(measure, Measure { ui_family: "Other".into(), ..measure.clone() });
    assert_ne!(measure, Measure { code_family: "Other".into(), ..measure.clone() });
}

/// A view in an 800×500 zone (`SplitHost`, unsplit), its conversation ten
/// long single-paragraph agent messages, each one tall list item.
fn tall_view() -> (Zone, Entity<AgentView>, &'static mut VisualTestContext) {
    let mut app = app();
    let mut zone = Zone::new(None, &mut app);
    let agent = zone.agent.clone();
    let (host, cx) = app.add_window_view(|window, cx| {
        let view = cx.new(|cx| AgentView::new(agent, Theme::default(), None, window, cx));
        SplitHost { view, split: false }
    });
    let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
    let mut events = vec![ready(), added(1, user("go"))];
    for n in 0..10u64 {
        let text = format!("{n} {}", "word ".repeat(600));
        events.push(added(n + 2, crate::agent::test_support::agent(&text)));
    }
    events.push(ended(StopReason::EndTurn));
    zone.feed(&events);
    settle(cx);
    let view = host.read_with(cx, |host, _| host.view.clone());
    (zone, view, cx)
}

/// Pages up from the end until an item's middle is at the view's top.
fn away_in_an_item(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> gpui::ListOffset {
    for _ in 0..10 {
        view.update(cx, |view, cx| view.page(PageDirection::Up, cx));
        cx.run_until_parked();
        let top = view.read_with(cx, |view, cx| view.scroller.read(cx).scroll_top());
        if top.offset_in_item > px(0.) && top.item_ix > 2 {
            return top;
        }
    }
    panic!("no item's middle reached the top");
}

/// The item at the view's top: its index, where it is drawn and how far
/// into it the view starts, as a fraction of its height.
fn top_item(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> (usize, gpui::Bounds<Pixels>, f32) {
    let viewport = cx.debug_bounds("message-scroller").expect("the scroller is drawn");
    view.read_with(cx, |view, cx| {
        let scroller = view.scroller.read(cx);
        let ix = scroller.scroll_top().item_ix;
        let bounds = scroller.item_bounds(ix).expect("the top item is drawn");
        (ix, bounds, f32::from(viewport.top() - bounds.top()) / f32::from(bounds.size.height))
    })
}

/// The spec's "A config reload while reading back": a theme change at the
/// same size leaves the view where it is.
#[test]
fn a_reload_with_the_same_size_leaves_the_view_where_it_is() {
    let (_zone, view, cx) = tall_view();
    let before = away_in_an_item(&view, cx);
    let dark = crate::theme::builtin_theme("brindle-dark").expect("a built-in");
    view.update(cx, |view, cx| view.set_profile(dark, None, cx));
    cx.run_until_parked();
    let after = view.read_with(cx, |view, cx| view.scroller.read(cx).scroll_top());
    assert_eq!((after.item_ix, after.offset_in_item), (before.item_ix, before.offset_in_item));
}

/// The spec's "A zoom while reading back": the item at the top stays at
/// the same fraction of its new height, and a page up moves the view by a
/// page through items above measured at the new size, not the old.
#[test]
fn a_zoom_remeasures_and_keeps_the_top_entry() {
    let (_zone, view, cx) = tall_view();
    away_in_an_item(&view, cx);
    let (ix, _, fraction) = top_item(&view, cx);
    cx.update(|_, cx| gpui::BorrowAppContext::update_global::<Settings, _>(cx, |settings, _| settings.zoom += 6.));
    cx.run_until_parked();
    let (after, bounds, zoomed) = top_item(&view, cx);
    assert_eq!(after, ix, "the same entry at the top");
    assert!((zoomed - fraction).abs() < 0.01, "at {zoomed} of its height, {fraction} before the zoom");
    let viewport = cx.debug_bounds("message-scroller").expect("drawn");
    let page = f32::from(viewport.size.height) - 24.;
    view.update(cx, |view, cx| view.page(PageDirection::Up, cx));
    cx.run_until_parked();
    let moved = view.read_with(cx, |view, cx| view.scroller.read(cx).item_bounds(ix)).expect("still in view");
    assert!(
        (f32::from(moved.top() - bounds.top()) - page).abs() < 1.,
        "a page up moved the entry from {:?} to {:?}, not by {page}",
        bounds.top(),
        moved.top()
    );
}

/// The spec's "Reading a code block while it streams": away with a growing
/// agent part's middle at the top, more lines arrive and its top stays.
#[test]
fn a_streaming_fence_at_the_top_keeps_its_lines() {
    let mut app = app();
    let mut zone = Zone::new(None, &mut app);
    let agent = zone.agent.clone();
    let (host, cx) = app.add_window_view(|window, cx| {
        let view = cx.new(|cx| AgentView::new(agent, Theme::default(), None, window, cx));
        SplitHost { view, split: false }
    });
    let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
    let lines = |from: usize, to: usize| (from..to).map(|n| format!("line {n}\n")).collect::<String>();
    zone.feed(&[
        ready(),
        added(1, user("go")),
        working(),
        added(2, crate::agent::test_support::agent(&format!("```\n{}", lines(0, 80)))),
    ]);
    settle(cx);
    let view = host.read_with(cx, |host, _| host.view.clone());
    // Up into the fence, the conversation's last block.
    let fence = view.read_with(cx, |view, cx| view.agent.read(cx).model().blocks().len() - 1);
    let mut top = None;
    for _ in 0..10 {
        view.update(cx, |view, cx| view.page(PageDirection::Up, cx));
        cx.run_until_parked();
        let at = view.read_with(cx, |view, cx| view.scroller.read(cx).scroll_top());
        if at.item_ix == fence && at.offset_in_item > px(0.) {
            top = Some(at);
            break;
        }
    }
    assert!(top.is_some(), "the fence's middle never reached the top");
    let (ix, before, _) = top_item(&view, cx);
    zone.feed(&[Event::Appended { id: EntryId(2), text: lines(80, 120) }]);
    settle(cx);
    let (after_ix, after, _) = top_item(&view, cx);
    assert_eq!((after_ix, after.top()), (ix, before.top()), "the fence's lines in view stayed put");
    assert!(after.size.height > before.size.height, "it grew");
}

/// A view that its host can stop drawing, as a hidden tab's zone.
struct HideHost {
    view: Entity<AgentView>,
    shown: bool,
}

impl Render for HideHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let root = div().w(px(800.)).h(px(500.)).flex().flex_col();
        if self.shown { root.child(self.view.clone()) } else { root }
    }
}

/// The spec's "A page that arrives in a hidden tab" (E-4): a short page
/// shows the Earlier row in view at the end, so a fetch is asked; the view
/// stops being drawn, the page arrives, and no other page is asked until
/// a frame shows the row in view again.
#[test]
fn a_page_that_arrives_in_a_hidden_zone_asks_for_no_other() {
    use crate::agent::transcript::{PAGE_BYTES, Transcript};
    let mut app = app();
    let mut zone = Zone::new(None, &mut app);
    let agent = zone.agent.clone();
    let (host, cx) = app.add_window_view(|window, cx| {
        let view = cx.new(|cx| AgentView::new(agent, Theme::default(), None, window, cx));
        HideHost { view, shown: true }
    });
    let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
    // Thoughts, each closed once another follows: a page of them is a few
    // short rows, so the Earlier row is in view at the end.
    let mut server = Transcript::new();
    let mut events = vec![ready(), added(1, user("go"))];
    for n in 0..40u64 {
        events.push(added(n + 2, Entry::Thought { text: format!("{n} {}", "x".repeat(100 * 1024)) }));
    }
    events.push(ended(StopReason::EndTurn));
    for event in &events {
        server.apply(event).unwrap();
    }
    zone.sink.replay(true);
    zone.sink.transcript(server.page(PAGE_BYTES).iter().map(Event::to_value).collect()).unwrap();
    zone.sink.replay(false);
    settle(cx);
    let fetches = |zone: &Zone| zone.calls.borrow().iter().filter(|call| matches!(call, Call::Fetch(..))).count();
    assert_eq!(fetches(&zone), 1, "the row in view at the end asks: {:?}", zone.calls.borrow());
    let request = zone.last_request();

    let host = host.clone();
    let set_shown = move |shown: bool, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            host.update(cx, |host, cx| {
                host.shown = shown;
                cx.notify();
            })
        });
        cx.run_until_parked();
    };
    set_shown(false, cx);
    let window = zone.shared.lock().transcript().window().expect("paged");
    let fetched = server.fetch(window.from, PAGE_BYTES);
    zone.sink.page(request, fetched.events.iter().map(Event::to_value).collect(), Some(fetched.more)).unwrap();
    zone.sink.reply(request, Ok(()));
    settle(cx);
    assert_eq!(fetches(&zone), 1, "a hidden zone asks for no other page: {:?}", zone.calls.borrow());

    set_shown(true, cx);
    settle(cx);
    assert_eq!(fetches(&zone), 2, "shown with the row in view, it asks again");
}

/// OpenSpec change `agents-absorb-cost` decision 7: the permission
/// handles are rebuilt only when the pending set changes, not on every
/// streamed chunk.
#[test]
fn a_streaming_message_doesnt_rebuild_permission_handles() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), working(), added(2, permission()), added(3, crate::agent::test_support::agent("a"))]);
    let rebuilds = |f: &mut Fixture| f.view.read_with(f.cx, |view, _| view.permission_rebuilds);
    let before = rebuilds(&mut f);
    for text in [" b", " c", " d"] {
        f.feed(&[Event::Appended { id: EntryId(3), text: text.into() }]);
    }
    assert_eq!(rebuilds(&mut f), before, "the set didn't change");
    assert!(f.view.read_with(f.cx, |view, _| view.permission_handle(EntryId(2), "reject-once").is_some()));
    f.feed(&[Event::Answered { id: EntryId(2), outcome: PermissionOutcome::Cancelled }]);
    assert_eq!(rebuilds(&mut f), before + 1, "answered: the set changed");
    assert!(f.view.read_with(f.cx, |view, _| view.permission_handle(EntryId(2), "reject-once").is_none()));
}

/// OpenSpec change `agents-session-info` decision 5, as
/// `agents-ui-ai-elements` decision 9 draws it: the conversation's usage
/// is the prompt input's Context, warning from 80%, and none without
/// usage.
#[test]
fn the_contexts_usage_is_the_prompt_inputs_context() {
    let mut f = Fixture::new();
    let usage = |used, size| Event::Conversation {
        conversation: Conversation {
            id: "sess-1".into(),
            cwd: "/home/u/src".into(),
            continuation: Continuation::Resume,
            title: None,
            usage: Some(crate::agent::transcript::ContextUsage { used, size }),
            retitle: false,
            fork: false,
            details: Default::default(),
        },
    };
    let shown = |f: &mut Fixture| {
        f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).context().map(|c| (c.trigger.to_string(), c.warning)))
    };
    f.feed(&[ready()]);
    assert_eq!(shown(&mut f), None);
    f.feed(&[usage(29_754, 400_000)]);
    assert_eq!(shown(&mut f), Some(("7% context".into(), false)));
    f.feed(&[usage(340_000, 400_000)]);
    assert_eq!(shown(&mut f), Some(("85% context".into(), true)));
}

/// `agents-billing-plan` 5.3, as G10 draws the Context's `Cost` row: a
/// continued conversation's card reads the host's total (`$0.42`, not the
/// agent's own running `$0.12`), a subscription's as list price (`$0.42
/// list price`), and a billed and a list-price amount stay apart.
#[test]
fn the_contexts_cost_row_reads_the_hosts_total_with_its_kind() {
    use crate::agent::transcript::{Billing, Cost, Nano, SessionDetails, SpentCost};
    let mut f = Fixture::new();
    let spent = |billing, nano| SpentCost { billing, currency: "USD".into(), nano: Nano::new(nano) };
    let conversation = |spent: Vec<SpentCost>| Event::Conversation {
        conversation: Conversation {
            id: "sess-1".into(),
            cwd: "/home/u/src".into(),
            continuation: Continuation::Resume,
            title: None,
            usage: Some(crate::agent::transcript::ContextUsage { used: 29_754, size: 400_000 }),
            retitle: false,
            fork: false,
            details: SessionDetails {
                cost: Some(Cost { amount: serde_json::Number::from_f64(0.12).unwrap(), currency: "USD".into() }),
                spent,
                ..SessionDetails::default()
            }
            .into(),
        },
    };
    let cost = |f: &mut Fixture| f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).context().and_then(|c| c.cost.as_ref().map(|s| s.to_string())));
    f.feed(&[ready()]);
    f.feed(&[conversation(Vec::new())]);
    assert_eq!(cost(&mut f).as_deref(), Some("$0.12"), "no total from the host: the agent's own figure");
    f.feed(&[conversation(vec![spent(Billing::Billed, 420_000_000)])]);
    assert_eq!(cost(&mut f).as_deref(), Some("$0.42"), "a continued conversation's total");
    f.feed(&[conversation(vec![spent(Billing::Subscription, 420_000_000)])]);
    assert_eq!(cost(&mut f).as_deref(), Some("$0.42 list price"), "a subscription's, as list price");
    f.feed(&[conversation(vec![spent(Billing::Billed, 420_000_000), spent(Billing::Subscription, 100_000_000)])]);
    assert_eq!(cost(&mut f).as_deref(), Some("$0.42, $0.10 list price"), "never added");
}

/// G10: the model's Context as the component's values, its limits as
/// sections, a share as the bar's.
#[test]
fn the_context_values_carry_the_counts_the_cost_and_the_limits() {
    let shown = ContextShown {
        trigger: "7% context".into(),
        level: UsageLevel::High,
        window: Some(model::WindowShown { counts: "29.8k / 400k".into(), percent: Some(7), level: UsageLevel::Normal }),
        cost: Some("$0.20".into()),
        limits: vec![model::LimitSection { name: "Week".into(), percent: 81, label: "81% · resets 2d".into(), level: UsageLevel::High }],
    };
    let values = context_values_of(shown);
    assert_eq!((values.trigger.as_ref(), values.warning), ("7% context", true));
    let texts = (values.counts.as_ref().map(|s| s.to_string()), values.cost.as_ref().map(|s| s.to_string()));
    assert_eq!(texts, (Some("29.8k / 400k".into()), Some("$0.20".into())));
    assert_eq!(values.share, Some(0.07_f32));
    assert_eq!(
        values.limits,
        vec![ContextLimit { name: "Week".into(), label: "81% · resets 2d".into(), share: 0.81, warning: true }]
    );
}

/// Decision 8: the add button's menu is Attach File… and Paste Image.
#[test]
fn the_add_menu_holds_attach_file_and_paste_image() {
    let labels: Vec<_> = add_items().into_iter().map(|item| item.label.to_string()).collect();
    assert_eq!(labels, ["Attach File…", "Paste Image"]);
}

/// Decision 5: the wait runs from the precise clock to the next whole
/// second the note could change at, and is none once it has come.
#[test]
fn the_limits_timer_waits_for_the_next_change() {
    let now = Duration::from_millis(1_800_000_000_250);
    assert_eq!(limit_wait(EpochSeconds(1_800_000_031), now), Duration::from_millis(30_750));
    assert_eq!(limit_wait(EpochSeconds(1_800_000_000), now), Duration::ZERO, "past");
    assert_eq!(limit_wait(EpochSeconds(0), now), Duration::ZERO);
}

/// Decision 5: a limit shows beside the usage and the zone draws it again
/// when its text steps, with no update from the agent.
#[test]
fn the_limit_follows_the_clock() {
    let mut f = Fixture::new();
    let note = |f: &mut Fixture| f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).context().cloned());
    let timer = |f: &mut Fixture| f.view.read_with(f.cx, |view, _| view.limit_timer.as_ref().map(|(at, _)| *at));
    f.feed(&[ready()]);
    assert_eq!(timer(&mut f), None, "no limit, no timer");
    let now = wall_clock().as_secs();
    // An hour and 30 s left, rounded: `1h` until under an hour is left.
    let reset = now + 3_600 + 30;
    let usage: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&format!(
        r#"{{"_meta":{{"_claude/rateLimit":{{"unifiedWindows":{{"five_hour":{{"utilization":0.4,"resetsAt":{reset},"status":"allowed"}}}}}}}}}}"#
    ))
    .expect("json");
    f.feed(&[Event::Conversation {
        conversation: Conversation {
            id: "sess-1".into(),
            cwd: "/home/u/src".into(),
            continuation: Continuation::Resume,
            title: None,
            usage: None,
            retitle: false,
            fork: false,
            details: Box::new(crate::agent::transcript::SessionDetails { usage, ..Default::default() }),
        },
    }]);
    let shown = note(&mut f).expect("the limit shows");
    assert_eq!(shown.trigger.as_ref(), "5h 40%", "with neither usage nor cost, the nearest limit");
    assert!(shown.limits[0].label.starts_with("40% · resets "), "{shown:?}");
    let at = timer(&mut f).expect("a timer for the next step");
    assert!(at.0 > now && at.0 <= reset - 3_600 + 1, "{at:?}");
}

fn checklist_plan(id: &str, items: &[(&str, crate::agent::transcript::ItemStatus)]) -> Event {
    use crate::agent::transcript::{Plan, PlanBody, Priority};
    let items = items
        .iter()
        .map(|(text, status)| crate::agent::transcript::PlanItem {
            text: (*text).into(),
            status: status.clone(),
            priority: Priority::Medium,
        })
        .collect();
    Event::Plan { plan: Plan { id: id.into(), body: PlanBody::Items { items, omitted: 0 } } }
}

/// `agents-plans` 6.1: the block shows above the prompt input only while
/// the session has a plan, outside the conversation's scroller; a press on
/// its line opens it and keeps the keyboard in the prompt input, and adds
/// no stop.
#[test]
fn the_plan_shows_above_the_prompt_and_a_press_opens_it() {
    use crate::agent::transcript::ItemStatus;
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    assert!(f.cx.debug_bounds("agent-plans").is_none(), "no plan, no block");
    let stops = f.tabs(3);
    f.focus_prompt();
    f.feed(&[checklist_plan("", &[("Read the test", ItemStatus::Completed), ("Fix it", ItemStatus::InProgress)])]);
    let block = f.cx.debug_bounds("agent-plans").expect("the block");
    let prompt = f.cx.debug_bounds("agent-prompt-drop").expect("the prompt input");
    assert!(block.bottom() <= prompt.top(), "{block:?} above {prompt:?}");
    assert!(f.cx.debug_bounds("plan-content").is_none(), "closed");
    let current = f.cx.debug_bounds("trace-title").expect("the plan's title");
    f.cx.simulate_click(current.center(), Modifiers::none());
    f.settle();
    assert!(f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().plans().open()));
    let open = f.cx.debug_bounds("agent-plans").expect("the block");
    assert!(open.size.height > current.size.height * 2., "open: {open:?}");
    let prompt = f.prompt_handle();
    assert_eq!(f.focused(), Some(prompt), "the keyboard stays in the prompt input");
    f.cx.simulate_input("x");
    assert_eq!(f.draft(), "x");
    assert_eq!(f.tabs(3), stops, "the plan adds no stop");
    // The action closes it again.
    f.focus_prompt();
    f.cx.dispatch_action(crate::actions::ToggleAgentPlan);
    f.settle();
    assert!(!f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().plans().open()), "the action closed it");
    // (A selector that was drawn keeps its last bounds, so the block's
    // height says whether the content shows.)
    let block = f.cx.debug_bounds("agent-plans").expect("the block");
    let trigger = f.cx.debug_bounds("trace-line").expect("its line");
    assert!(block.size.height < trigger.size.height * 2., "closed again: the line alone");
    f.feed(&[Event::PlanRemoved { id: String::new() }]);
    // Removed, nothing is drawn for it: the view draws the block only from
    // a plan the model holds (the e2e cases read the dump).
    assert!(f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().plans().is_empty()));
}

/// `agents-antigravity-steps`: what the server sends for Antigravity's
/// `update_steps` calls is a plan under its own id, and no tool entry. The
/// block shows above the prompt with the last list, one plan however many
/// lists came; the conversation holds the turn's text and nothing else.
#[test]
fn antigravitys_steps_show_as_the_plan_and_leave_no_tool_row() {
    use crate::agent::transcript::ItemStatus;
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("fix calc.py"))]);
    let items_before = f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().item_count());
    f.feed(&[checklist_plan(
        "antigravity-steps",
        &[("Read calc.py", ItemStatus::InProgress), ("Fix it", ItemStatus::Pending)],
    )]);
    f.feed(&[checklist_plan(
        "antigravity-steps",
        &[("Read calc.py", ItemStatus::Completed), ("Fix it", ItemStatus::InProgress)],
    )]);
    let block = f.cx.debug_bounds("agent-plans").expect("the block");
    let prompt = f.cx.debug_bounds("agent-prompt-drop").expect("the prompt input");
    assert!(block.bottom() <= prompt.top(), "{block:?} above {prompt:?}");
    let (plans, items) = f.view.read_with(f.cx, |view, cx| {
        let model = view.agent.read(cx).model();
        let plans: Vec<_> = model.plans().plans().iter().map(|plan| plan.id().to_owned()).collect();
        (plans, model.item_count())
    });
    assert_eq!(plans, ["antigravity-steps"]);
    assert_eq!(items, items_before, "the plan adds no row to the conversation");
}

/// `agents-plans` 6.2a: the dismiss mark asks for its plan and the action
/// for every plan; the plan stays until the server removes it.
#[test]
fn the_dismiss_mark_and_the_action_ask_the_server() {
    use crate::agent::transcript::ItemStatus;
    let mut f = Fixture::new();
    f.feed(&[ready(), checklist_plan("design", &[("Draw it", ItemStatus::Pending)])]);
    let mark = f.cx.debug_bounds("plan-dismiss").expect("a dismiss mark");
    f.cx.simulate_click(mark.center(), Modifiers::none());
    f.settle();
    f.cx.dispatch_action(crate::actions::AgentDismissPlan);
    f.settle();
    let dismissals: Vec<Call> = f.calls().into_iter().filter(|call| matches!(call, Call::DismissPlan(_))).collect();
    assert_eq!(dismissals, [Call::DismissPlan(Some("design".into())), Call::DismissPlan(None)]);
    assert!(!f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().plans().open()), "the mark didn't open it");
    assert!(f.cx.debug_bounds("agent-plans").is_some(), "still shown until the server says");
}

/// A model option with two grouped choices, `opus` current.
fn model_options() -> Event {
    use crate::agent::transcript::{OptionCategory, OptionChoice, OptionControl, SessionOption};
    let choice = |value: &str, name: &str| OptionChoice {
        value: value.into(),
        name: name.into(),
        description: None,
        group: Some("Anthropic".into()),
        efforts: None,
        mode: None,
    };
    let model = SessionOption {
        id: "model".into(),
        name: "Model".into(),
        description: None,
        category: OptionCategory::Model,
        kind: OptionControl::Select { current: "opus".into(), choices: vec![choice("opus", "Opus"), choice("sonnet", "Sonnet")] },
        default: None,
        recommended: None,
    };
    Event::options(vec![model])
}

/// 4.2: a press on `Opus` opens its dropdown below it, the current choice
/// checked under its group's label; choosing another asks the server to
/// set it, and the press moves no stop.
#[test]
fn a_press_on_an_option_opens_its_menu_and_a_choice_asks_the_server() {
    let mut f = Fixture::new();
    f.feed(&[ready(), model_options()]);
    let stops = f.tabs(2);
    f.focus_prompt();
    let menu = f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).footer_menu("model").cloned()).expect("a dropdown");
    let button = f.cx.debug_bounds("prompt-footer-0").expect("the Opus button");
    f.cx.simulate_click(button.center(), Modifiers::none());
    f.settle();
    assert!(menu.read_with(f.cx, |menu, _| menu.is_open()), "the press opened its menu");
    let entries = menu.read_with(f.cx, |menu, _| menu.entries().to_vec());
    // Headed by its name (`agents-ui-reference-gaps`), then its group.
    assert_eq!(entries[..2], [MenuEntry::Label("Model".into()), MenuEntry::Label("Anthropic".into())]);
    let checked: Vec<_> = entries.iter().filter_map(MenuEntry::item).filter(|item| item.checked == Some(true)).map(|item| item.label.to_string()).collect();
    assert_eq!(checked, ["Opus"]);
    assert!(f.cx.debug_bounds("ui-menu-check").is_some(), "the check is drawn");
    f.cx.simulate_keystrokes("down down enter");
    f.settle();
    let sets: Vec<Call> = f.calls().into_iter().filter(|call| matches!(call, Call::SetOption(..))).collect();
    let sonnet = brindle_remote_protocol::client::OptionValue::Choice { value: "sonnet".into() };
    assert_eq!(sets, [Call::SetOption("model".into(), sonnet)]);
    f.focus_prompt();
    assert_eq!(f.tabs(2), stops, "the option adds no stop");
}

/// `agents-ui-reference-gaps`'s "Shown", "Two defaults told apart" and
/// "Resolved": every option is labelled by its name, in the categories'
/// order; a default with nothing resolved reads `Default`, and one that
/// resolves reads its choice, the stand-in left out of the menu.
#[test]
fn option_buttons_are_labelled_and_show_a_resolved_default() {
    use crate::agent::transcript::{OptionCategory, OptionChoice, OptionControl, OptionDefault, SessionOption};
    let choice = |value: &str, name: &str| OptionChoice {
        value: value.into(),
        name: name.into(),
        description: None,
        group: None,
        efforts: None,
        mode: None,
    };
    let select = |id: &str, name: &str, category, current: &str, choices: Vec<OptionChoice>, default| SessionOption {
        id: id.into(),
        name: name.into(),
        description: None,
        category,
        kind: OptionControl::Select { current: current.into(), choices },
        default,
        recommended: None,
    };
    let efforts = || vec![choice("default", "Default"), choice("low", "Low"), choice("medium", "Medium"), choice("high", "High")];
    let shown = |f: &mut Fixture| -> Vec<(String, String)> {
        let footer = f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).footer().to_vec());
        footer.iter().map(|item| (item.label().to_string(), item.value().to_string())).collect()
    };
    let mut f = Fixture::new();
    let first = vec![
        select("effort", "Effort", OptionCategory::ThoughtLevel, "medium", vec![choice("medium", "Medium")], None),
        select("model", "Model", OptionCategory::Model, "opus", vec![choice("opus", "Opus")], None),
        select("mode", "Mode", OptionCategory::Mode, "auto", vec![choice("auto", "Auto")], None),
    ];
    f.feed(&[ready(), Event::options(first)]);
    let want = [("Mode", "Auto"), ("Model", "Opus"), ("Effort", "Medium")];
    assert_eq!(shown(&mut f), want.map(|(a, b)| (a.to_string(), b.to_string())));
    assert!(f.cx.debug_bounds("button-lead Model").is_some(), "labelled");
    let two = vec![
        select("effort", "Effort", OptionCategory::ThoughtLevel, "default", efforts(), None),
        select("agent", "Agent", OptionCategory::ModelConfig, "default", vec![choice("default", "Default")], None),
    ];
    f.feed(&[Event::options(two)]);
    let want = [("Effort", "Default"), ("Agent", "Default")];
    assert_eq!(shown(&mut f), want.map(|(a, b)| (a.to_string(), b.to_string())));
    let resolves = Some(OptionDefault { choice: "default".into(), resolves_to: "high".into() });
    let resolved = vec![select("effort", "Effort", OptionCategory::ThoughtLevel, "default", efforts(), resolves)];
    f.feed(&[Event::options(resolved)]);
    assert_eq!(shown(&mut f), [("Effort".to_string(), "High".to_string())]);
    let menu = f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).footer_menu("effort").cloned()).expect("a dropdown");
    let entries = menu.read_with(f.cx, |menu, _| menu.entries().to_vec());
    let rows: Vec<_> = entries.iter().filter_map(MenuEntry::item).map(|item| (item.label.to_string(), item.checked)).collect();
    let want = [("Low", Some(false)), ("Medium", Some(false)), ("High", Some(true))];
    assert_eq!(rows, want.map(|(a, b)| (a.to_string(), b)));
    assert_eq!(entries[0], MenuEntry::Label("Effort".into()));
}

/// `agents-ui-reference-gaps`'s "An option that is on" and "A toggle": an
/// on/off option is a button reading its name muted, then `Off`; its menu,
/// headed by its name, holds `On` and `Off`, `Off` checked; choosing `On`
/// asks the server, and the button reads `On` once the server confirms.
#[test]
fn an_on_off_option_is_a_menu_of_on_and_off() {
    use crate::agent::transcript::{OptionCategory, OptionControl, SessionOption};
    let fast = |on| {
        Event::options(vec![SessionOption {
            id: "fast".into(),
            name: "Fast mode".into(),
            description: None,
            category: OptionCategory::Model,
            kind: OptionControl::Toggle { on },
            default: None,
            recommended: None,
        }])
    };
    let mut f = Fixture::new();
    f.feed(&[ready(), fast(false)]);
    let stops = f.tabs(2);
    f.focus_prompt();
    assert!(f.cx.debug_bounds("button-lead Fast mode").is_some(), "its name, muted");
    let footer = f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).footer().to_vec());
    assert_eq!(footer[0].value(), SharedString::from("Off"));
    let menu = f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).footer_menu("fast").cloned()).expect("a dropdown");
    let button = f.cx.debug_bounds("prompt-footer-0").expect("the button");
    f.cx.simulate_click(button.center(), Modifiers::none());
    f.settle();
    assert!(menu.read_with(f.cx, |menu, _| menu.is_open()));
    let entries = menu.read_with(f.cx, |menu, _| menu.entries().to_vec());
    assert_eq!(entries[0], MenuEntry::Label("Fast mode".into()));
    let rows: Vec<_> = entries.iter().filter_map(MenuEntry::item).map(|item| (item.label.to_string(), item.checked)).collect();
    assert_eq!(rows, [("On".to_string(), Some(false)), ("Off".to_string(), Some(true))]);
    f.cx.simulate_keystrokes("down enter");
    f.settle();
    let sets: Vec<Call> = f.calls().into_iter().filter(|call| matches!(call, Call::SetOption(..))).collect();
    let on = brindle_remote_protocol::client::OptionValue::Toggle { on: true };
    assert_eq!(sets, [Call::SetOption("fast".into(), on)]);
    let footer = f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).footer().to_vec());
    assert_eq!(footer[0].value(), SharedString::from("Off"), "unchanged until the server confirms");
    f.feed(&[fast(true)]);
    let footer = f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).footer().to_vec());
    assert_eq!(footer[0].value(), SharedString::from("On"));
    f.focus_prompt();
    assert_eq!(f.tabs(2), stops, "the option adds no stop");
}

/// 4.2: the add button's Attach File… asks the window for a path for this
/// zone, as `agent_attach_file` does.
#[test]
fn the_add_buttons_attach_file_asks_for_a_path() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    let asked = std::rc::Rc::new(std::cell::Cell::new(0));
    let agent = f.zone.agent.clone();
    let seen = asked.clone();
    f.cx.update(|_, cx| {
        cx.subscribe(&agent, move |_, ask: &crate::agent::AgentAsk, _| {
            if matches!(ask, crate::agent::AgentAsk::AttachFile) {
                seen.set(seen.get() + 1);
            }
        })
        .detach();
    });
    let menu = f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).add_menu().clone());
    menu.update(f.cx, |_, cx| cx.emit(brindle_ui::MenuEvent::Selected(ItemKey::new(ATTACH_FILE))));
    f.settle();
    assert_eq!(asked.get(), 1);
}

/// G16: a choosing agent's screen is an Empty in the conversation's place,
/// its reason the description and the prompt input's buttons its content,
/// which keep their stops (tab from the prompt reaches Conversations…).
#[test]
fn the_choosing_screen_is_an_empty_with_the_buttons() {
    let mut f = Fixture::new();
    let asked = std::rc::Rc::new(std::cell::Cell::new(0));
    let (agent, seen) = (f.zone.agent.clone(), asked.clone());
    f.cx.update(|_, cx| {
        cx.subscribe(&agent, move |_, ask: &crate::agent::AgentAsk, _| {
            if matches!(ask, crate::agent::AgentAsk::Conversations) {
                seen.set(seen.get() + 1);
            }
        })
        .detach();
    });
    f.feed(&[Event::Agent { state: AgentState::Choosing { message: None } }]);
    assert!(f.cx.debug_bounds("agent-choosing").is_some(), "the screen shows");
    assert!(f.cx.debug_bounds("ui-empty-title").is_some(), "its title");
    assert!(f.cx.debug_bounds("agent-choosing-buttons").is_some(), "its buttons");
    let empty = f.cx.debug_bounds("agent-choosing").expect("drawn");
    let prompt = f.cx.debug_bounds("agent-prompt-drop").expect("drawn");
    assert!(empty.bottom() <= prompt.top(), "in the conversation's place, above the prompt input");
    assert!(f.reason().is_some(), "the prompt input still holds the reason (the dump's)");
    f.cx.simulate_keystrokes("tab");
    let stop = f.cx.update(|window, cx| f.view.read(cx).focused_stop(window, cx));
    assert_eq!(stop.as_deref(), Some("conversations"));
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(asked.get(), 1, "Conversations… opens the conversations palette");
}

/// G15: a press on a kept text's Attachment opens the sheet with focus
/// inside; escape closes it and gives focus back to the row it was opened
/// from, which is no stop.
#[test]
fn closing_an_attachments_sheet_gives_focus_back_to_its_row() {
    use crate::agent::transcript::AttachmentId;
    let mut f = Fixture::new();
    let kept = Attachment::Text { id: AttachmentId(1), name: "out".into(), bytes: 2, at: None };
    f.feed(&[ready(), added(1, Entry::User { text: "see".into(), attachments: vec![kept], point: None, steered: false })]);
    let stops = f.tabs(2);
    f.focus_prompt();
    let row = f.cx.debug_bounds("agent-attached-text").expect("the attachment");
    f.cx.simulate_click(row.center(), Modifiers::none());
    f.settle();
    let stop = f.cx.update(|window, cx| f.view.read(cx).focused_stop(window, cx));
    assert_eq!(stop.as_deref(), Some("sheet"), "focus went into the sheet");
    f.cx.simulate_keystrokes("escape");
    f.settle();
    let stop = f.cx.update(|window, cx| f.view.read(cx).focused_stop(window, cx));
    assert_eq!(stop.as_deref(), Some("attachment:1:0"), "back to the row");
    f.focus_prompt();
    assert_eq!(f.tabs(2), stops, "the row is no stop");
}

/// Gap G4: each notice level's marker icon, the error one destructive.
#[test]
fn notices_are_markers_with_an_icon_per_level() {
    assert_eq!(notice_marker(NoticeLevel::Info), (Icon::Info, false));
    assert_eq!(notice_marker(NoticeLevel::Warning), (Icon::TriangleAlert, false));
    assert_eq!(notice_marker(NoticeLevel::Error), (Icon::CircleAlert, true));
}

/// `agents-ui-ai-elements` 4.1: the agent's reply fills the row (the
/// ghost bubble, no surface: `brindle-ui`'s
/// `the_person_is_muted_and_the_agent_on_no_surface`), a failed command's
/// line is an error (red, `trace.rs`'s `status_colours`), and an answered
/// permission is one trace line.
#[test]
fn the_reply_fills_the_row_a_failed_line_errs_and_an_answer_is_one_line() {
    use crate::agent::transcript::{ToolKind, ToolStatus};
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("hi")), added(2, Entry::agent("Hello there."))]);
    f.cx.run_until_parked();
    let bubble = f.cx.debug_bounds("bubble").expect("the reply's bubble");
    let list = f.cx.debug_bounds("message-scroller").expect("the list");
    assert!(bubble.size.width > list.size.width * 0.8, "the reply fills the row: {bubble:?} in {list:?}");
    f.feed(&[added(3, Entry::tool("call_2".into(), "cargo test".into(), ToolKind::Execute, ToolStatus::Failed))]);
    let status = f.view.read_with(f.cx, |view, cx| match &view.agent.read(cx).model().blocks().last().map(|b| &b.body) {
        Some(BlockBody::Tool { status, exit_failed, .. }) => tool::trace_status(*status, *exit_failed, false),
        other => panic!("a tool line, not {other:?}"),
    });
    assert_eq!(status, brindle_ui::TraceStatus::Error, "drawn in the destructive colour");
    f.feed(&[Event::Turn { state: TurnState::Blocked }, added(4, permission())]);
    f.feed(&[Event::Answered {
        id: EntryId(4),
        outcome: crate::agent::transcript::PermissionOutcome::Selected { option: "reject-once".into() },
    }]);
    f.cx.run_until_parked();
    let outcome = f.cx.debug_bounds("confirmation-outcome").expect("the answered request");
    let line = f.cx.debug_bounds("trace-line").expect("a trace line");
    assert!(outcome.size.height <= line.size.height * 1.5, "one line: {outcome:?}, a line {line:?}");
}

/// `agents-ui-ai-elements` 4.3: the plan's line reads `Plan: Run the
/// tests` and `3 of 7 done`, the summary the view hands its `Plan`.
#[test]
fn the_plan_line_names_the_current_step_and_the_count() {
    use crate::agent::transcript::ItemStatus::{Completed, InProgress, Pending};
    let mut f = Fixture::new();
    let items = [
        ("Read", Completed),
        ("Fix", Completed),
        ("Build", Completed),
        ("Run the tests", InProgress),
        ("Commit", Pending),
        ("Push", Pending),
        ("Review", Pending),
    ];
    f.feed(&[ready(), checklist_plan("", &items)]);
    let line = f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().plans().plans()[0].summary.line());
    assert_eq!(line, ("Plan: Run the tests".to_string(), Some("3 of 7 done".to_string())));
    assert!(f.cx.debug_bounds("agent-plans").is_some(), "drawn above the prompt input");
}

// Moved from the e2e suite (OpenSpec change `e2e-move-down`, task 2.1):
// what those cases drove through the launched app, driven here through the
// prompt input's keys and the zone's actions.

/// Was `agent-multiline`: shift-enter adds a line to the prompt, enter
/// sends both lines as one prompt, and its answer empties the input.
#[test]
fn shift_enter_adds_a_line_and_enter_sends_both_as_one_prompt() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    f.cx.simulate_input("line one");
    f.cx.simulate_keystrokes("shift-enter");
    f.cx.simulate_input("line two");
    assert!(f.calls().is_empty(), "shift-enter sends nothing");
    assert_eq!(f.draft(), "line one\nline two");
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.calls(), [Call::Prompt("line one\nline two".into())]);
    f.zone.sink.reply(1, Ok(()));
    f.feed(&[
        added(1, user("line one\nline two")),
        working(),
        added(2, crate::agent::test_support::agent("first\nsecond")),
        ended(StopReason::EndTurn),
    ]);
    assert_eq!(f.draft(), "", "the answered prompt left the input");
    let said = f.zone.agent.read_with(f.cx, |agent, _| agent.model().last_agent_message());
    assert_eq!(said.as_deref(), Some("first\nsecond"));
}

/// Was `agent-cancel`: escape during a turn with a draft typed sends the
/// cancel, and the draft stays in the input through the turn's end, the
/// zone idle again.
#[test]
fn escape_during_a_turn_cancels_it_and_keeps_the_draft() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("hi")), working()]);
    f.cx.simulate_input("draft");
    f.cx.simulate_keystrokes("escape");
    assert_eq!(f.calls(), [Call::Cancel]);
    assert_eq!(f.draft(), "draft", "escape stops the turn, not the draft");
    f.feed(&[Event::Turn { state: TurnState::Cancelling }, ended(StopReason::Cancelled)]);
    assert_eq!(f.draft(), "draft");
    let status = f.zone.agent.read_with(f.cx, |agent, _| agent.status());
    assert_eq!(status, Some(brindle_term_core::status::State::Idle), "idle");
}

/// Was `agent-scroll`: a conversation longer than the zone is at its end;
/// shift-pageup, through the zone's keymap, leaves it; Scroll Agent to
/// Bottom returns to it.
#[test]
fn shift_pageup_leaves_the_end_and_scroll_to_bottom_returns() {
    let mut f = Fixture::new();
    long_turn(&mut f);
    f.feed(&[ended(StopReason::EndTurn)]);
    let follow = |f: &mut Fixture| f.view.read_with(f.cx, |view, cx| view.scroller.read(cx).follow());
    assert_eq!(follow(&mut f), brindle_ui::Follow::AtEnd);
    f.cx.simulate_keystrokes("shift-pageup");
    f.settle();
    assert_eq!(follow(&mut f), brindle_ui::Follow::Away, "shift-pageup left the end");
    f.cx.dispatch_action(AgentScrollToBottom);
    f.settle();
    assert_eq!(follow(&mut f), brindle_ui::Follow::AtEnd, "back at the end");
}

/// Was `agent-markdown-copy`: Copy Last Code Block copies the last
/// message's last block as written, and Copy Last Agent Message the
/// message's Markdown source, fences and all, not its rendered text; a
/// paste into the prompt input shows each.
#[test]
fn the_copy_actions_copy_the_last_block_and_the_messages_source() {
    let answer = "First:\n\n```sh\necho one\n```\n\nThen:\n\n```\necho two\n```\n";
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("hi")), added(2, crate::agent::test_support::agent(answer)), ended(StopReason::EndTurn)]);
    let clipboard = |f: &mut Fixture| f.cx.read_from_clipboard().and_then(|item| item.text());
    f.cx.dispatch_action(CopyLastCodeBlock);
    assert_eq!(clipboard(&mut f).as_deref(), Some("echo two\n"));
    f.cx.dispatch_action(brindle_ui::TextInputPaste);
    f.settle();
    assert_eq!(f.draft(), "echo two\n");
    f.view.update(f.cx, |view, cx| view.prompt.update(cx, |prompt, cx| prompt.set_text("", cx)));
    f.cx.dispatch_action(CopyLastAgentMessage);
    assert_eq!(clipboard(&mut f).as_deref(), Some(answer), "the source");
    f.cx.dispatch_action(brindle_ui::TextInputPaste);
    f.settle();
    assert_eq!(f.draft(), answer);
}

/// The agent's two slash commands, `compact` and `context`.
fn two_commands() -> Event {
    let command = |name: &str| crate::agent::transcript::SlashCommand {
        name: name.into(),
        description: format!("Runs {name}"),
        hint: None,
        skill: None,
        sets: None,
        prefix: false,
    };
    Event::commands(vec![command("compact"), command("context")])
}

/// `agents-bounds-no-silent-loss` 4.5: the command list shows the list it
/// held while a paged one arrives, and every command of the paged list
/// once its last page is folded.
#[test]
fn the_command_list_shows_a_paged_list_once_it_is_whole() {
    use crate::agent::transcript::{ListPage, SlashCommand, command_pages};
    let mut f = Fixture::new();
    f.feed(&[ready(), two_commands()]);
    let paged: Vec<SlashCommand> = (0..200)
        .map(|n| SlashCommand {
            name: format!("long{n:03}"),
            description: "d".repeat(1024),
            hint: None,
            skill: None,
            sets: None,
            prefix: false,
        })
        .collect();
    let pages = command_pages(&paged);
    assert!(pages.len() > 2, "{}", pages.len());
    let (last, before) = pages.split_last().expect("pages");
    assert!(matches!(last, Event::Commands { page: ListPage { .. }, .. }));
    f.feed(before);
    f.cx.simulate_input("/");
    f.settle();
    let (rows, _) = completion_rows(&mut f).expect("a list on /");
    assert_eq!(&rows[..2], ["/compact".to_string(), "/context".to_string()], "the old list until the last page");
    assert!(!rows.iter().any(|row| row.starts_with("/long")), "{rows:?}");
    f.feed(std::slice::from_ref(last));
    f.view.update(f.cx, |view, cx| view.prompt.update(cx, |prompt, cx| prompt.set_text("", cx)));
    f.cx.simulate_input("/long");
    f.settle();
    let (rows, _) = completion_rows(&mut f).expect("a list on /long");
    let want: Vec<String> = paged.iter().map(|command| format!("/{}", command.name)).collect();
    assert_eq!(rows, want, "every command of the paged list");
}

/// The completion list's rows and highlighted row, if it shows.
fn completion_rows(f: &mut Fixture) -> Option<(Vec<String>, usize)> {
    f.zone.agent.read_with(f.cx, |agent, _| {
        let list = agent.model().completion()?;
        Some((list.items.iter().map(|item| item.label.clone()).collect(), list.highlighted))
    })
}

/// Was `agent-command-completion`: through the prompt input's keys, `/`
/// lists the agent's commands first, then Brindle's; `/co` and down narrow
/// to the two with the second highlighted; enter takes `/context `, and
/// enter after `now` sends `/context now` with the list gone. During a
/// turn with a queued prompt, escape closes the list without a cancel, and
/// tab then reaches the queue row's remove button.
#[test]
fn the_command_list_takes_the_prompt_inputs_keys() {
    let mut f = Fixture::new();
    f.feed(&[ready(), two_commands(), model_options()]);
    f.cx.simulate_input("/");
    f.settle();
    let (rows, highlighted) = completion_rows(&mut f).expect("a list on /");
    assert_eq!((&rows[..2], highlighted), (&["/compact".to_string(), "/context".to_string()][..], 0));
    assert!(rows.iter().any(|row| row == "/model"), "and Brindle's: {rows:?}");
    f.cx.simulate_keystrokes("down");
    f.settle();
    assert_eq!(completion_rows(&mut f).map(|(_, highlighted)| highlighted), Some(1), "down moves down");
    f.cx.simulate_input("co");
    f.cx.simulate_keystrokes("down");
    f.settle();
    assert_eq!(completion_rows(&mut f), Some((vec!["/compact".into(), "/context".into()], 1)));
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.draft(), "/context ");
    assert!(f.calls().is_empty(), "taking a command sends nothing");
    f.cx.simulate_input("now");
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.calls(), [Call::Prompt("/context now".into())]);
    assert_eq!(completion_rows(&mut f), None, "no list once sent");

    let mut f = Fixture::new();
    f.feed(&[ready(), two_commands(), added(1, user("hi")), working(), slot(waiting())]);
    f.cx.simulate_input("/co");
    f.settle();
    assert!(completion_rows(&mut f).is_some(), "the list shows");
    f.cx.simulate_keystrokes("escape");
    f.settle();
    assert_eq!(completion_rows(&mut f), None, "escape closed the list");
    assert!(f.calls().is_empty(), "and sent no cancel");
    f.cx.simulate_keystrokes("tab");
    let view = f.view.clone();
    let stop = f.cx.update(|window, cx| view.read(cx).focused_stop(window, cx));
    assert_eq!(stop.as_deref(), Some("queued:remove"), "with the list closed, tab is the zone's");
}

/// Was `agent-plan-settings`: `[agent] plan_details = "open"`, read from
/// the settings as the zone starts, shows a plan open at once; the action
/// closes it, and it stays closed across the agent's next update.
#[test]
fn plan_details_open_shows_the_plan_open_until_it_is_closed() {
    use crate::agent::transcript::ItemStatus::{Completed, InProgress, Pending};
    let mut f = Fixture::with_config(Some("[agent]\nplan_details = \"open\"\n"));
    f.feed(&[ready(), checklist_plan("", &[("Read the test", InProgress), ("Fix it", Pending), ("Run it", Pending)])]);
    let open = |f: &mut Fixture| f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().plans().open());
    assert!(open(&mut f), "open at once");
    assert!(f.cx.debug_bounds("plan-content").is_some(), "its items drawn");
    f.cx.dispatch_action(crate::actions::ToggleAgentPlan);
    f.settle();
    assert!(!open(&mut f), "the action closed it");
    f.feed(&[checklist_plan("", &[("Read the test", Completed), ("Fix it", InProgress), ("Run it", Pending)])]);
    assert!(!open(&mut f), "still closed after the update");
}

/// Was `agent-image-attach`: an image draft is sent as an upload, then the
/// prompt naming it; once the turn ends the draft is empty, no working
/// row shows, and the view has let the motion clock go.
#[test]
fn a_send_with_an_image_lets_the_motion_clock_go_at_the_turns_end() {
    use crate::agent::model::Draft;
    use crate::agent::transcript::{Attachment, AttachmentId, ImageType};
    use brindle_remote_protocol::client::{PromptAttachment, UploadKind};
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.resize(166, 1);
    let shot = Draft::image("shot.png", png.clone()).expect("a PNG");
    f.zone.agent.update(f.cx, |agent, cx| assert!(agent.attach_draft(shot, "shot.png", cx)));
    f.settle();
    let detail = f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).attachments()[0].detail.clone());
    assert_eq!(detail.as_ref().map(SharedString::as_ref), Some("PNG · 166 bytes"), "an image draft");
    let running = |f: &mut Fixture| f.cx.update(|_, cx| Motion::running(cx));
    f.cx.simulate_input("what is it?");
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.calls(), [Call::Upload(UploadKind::Png, "shot.png".into(), png.clone())]);
    f.zone.sink.upload_progress(1, png.len() as u64);
    f.settle();
    f.zone.sink.reply(1, Ok(()));
    f.settle();
    assert_eq!(f.calls(), [Call::PromptWith("what is it?".into(), vec![PromptAttachment::Upload { upload: 1, at: None }])]);
    f.zone.sink.reply(2, Ok(()));
    let image = Attachment::Image { id: AttachmentId(1), name: "shot.png".into(), kind: ImageType::Png, bytes: 166, at: None };
    f.feed(&[added(1, Entry::User { text: "what is it?".into(), attachments: vec![image], point: None, steered: false }), working()]);
    assert!(running(&mut f), "the turn's working row wants the clock");
    f.feed(&[added(2, crate::agent::test_support::agent("A picture.")), ended(StopReason::EndTurn)]);
    assert_eq!(f.draft(), "");
    assert!(f.zone.agent.read_with(f.cx, |agent, _| agent.model().attachments().is_empty()), "the draft emptied");
    assert_eq!(f.zone.agent.read_with(f.cx, |agent, _| agent.model().working_row()), None, "no working row");
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("agent-working").is_none(), "none drawn");
    assert!(!running(&mut f), "the clock is let go");
}

/// A fixture whose zone is the Fake profile's, working in the directory
/// `parts` name under the home directory (OpenSpec change
/// `agents-zone-breadcrumb`).
fn in_home_dir(parts: &[&str]) -> (Fixture, std::path::PathBuf) {
    let mut app = app();
    set_config(FAKE_PROFILE, &mut app);
    let home = dirs::home_dir().expect("a home directory");
    let dir = parts.iter().fold(home, |dir, part| dir.join(part));
    let profile = app.update(|cx| Settings::get(cx).config.profile("Fake").expect("the Fake profile").clone());
    let zone = app.update(|cx| Zone::linked(&profile, None, Some(dir.clone()), cx));
    let mut f = Fixture::over(zone, app);
    f.settle();
    (f, dir)
}

fn bounds_of(f: &mut Fixture, selector: &'static str) -> gpui::Bounds<gpui::Pixels> {
    f.cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} isn't drawn"))
}

/// `agents-zone-breadcrumb`'s "A local directory", "The only item" and
/// "Shown while starting": the breadcrumb directly above the prompt input
/// holds one item, the directory as `~/src/api` with the full path as its
/// tooltip, from before the agent is ready; the prompt input holds no
/// directory, and the dump's `--- agent` line still carries the full path.
#[test]
fn the_breadcrumb_above_the_prompt_says_where_the_session_works() {
    let (mut f, dir) = in_home_dir(&["src", "api"]);
    let full = dir.to_string_lossy().into_owned();
    let root = f.view.read_with(f.cx, |view, _| view.crumb_root.clone()).expect("a root crumb while starting");
    assert_eq!((root.0.as_ref(), root.1.as_ref()), ("~/src/api", full.as_str()));
    assert!(f.cx.debug_bounds("breadcrumb-item-0").is_some(), "drawn while starting");
    f.feed(&[ready()]);
    // The directory, then the conversation: a page until a subagent starts
    // (`agents-breadcrumb-menus`, decision 1).
    assert!(f.cx.debug_bounds("breadcrumb-item-0").is_some(), "the directory");
    assert!(f.cx.debug_bounds("breadcrumb-item-1").is_some(), "the main conversation");
    assert!(f.cx.debug_bounds("breadcrumb-item-2").is_none(), "no tasks button without a task");
    assert!(f.cx.debug_bounds("breadcrumb-separator-0").is_some(), "one separator between them");
    assert!(f.cx.debug_bounds("breadcrumb-separator-1").is_none());
    assert!(f.cx.debug_bounds("prompt-place-text").is_none(), "nothing in the prompt input");
    let (trail, prompt) = (bounds_of(&mut f, "agent-trail"), bounds_of(&mut f, "agent-prompt-drop"));
    assert!(trail.bottom() <= prompt.top(), "above the input: {trail:?} {prompt:?}");
    let agent = f.zone.agent.clone();
    let line = f.cx.update(|_, cx| {
        let agent = agent.read(cx);
        agent.model().wait_text(&agent.offer(cx), &links::plan_here, wall_now())
    });
    assert!(line.contains(&format!(" cwd={full:?}")), "{line}");
}

/// The directory's full path is a tooltip over the directory alone: resting
/// the pointer on it shows the path, and on the conversation's menu button
/// shows none.
#[test]
fn the_full_path_is_the_directorys_tooltip_alone() {
    use crate::test_support::a11y::A11yTree;
    use brindle_ui::a11y::Role;
    let (mut f, dir) = in_home_dir(&["src", "api"]);
    let full = dir.to_string_lossy().into_owned();
    f.feed(&[ready(), added(1, user("go")), super::tests::background::child_named(1, "Explore", crate::agent::transcript::ChildState::Running)]);
    f.cx.run_until_parked();
    let away = gpui::point(px(1.), px(600.));
    crate::test_support::a11y::activate(f.cx);
    let rest_on = |f: &mut Fixture, selector: &'static str| {
        let at = f.cx.debug_bounds(selector).expect("drawn").center();
        f.cx.simulate_mouse_move(away, None, Modifiers::none());
        f.cx.run_until_parked();
        f.cx.simulate_mouse_move(at, None, Modifiers::none());
        f.cx.executor().advance_clock(Duration::from_millis(800));
        f.cx.run_until_parked();
        f.cx.update(|window, _| window.refresh());
        A11yTree::read(f.cx).try_find(Role::Tooltip, &full).is_some()
    };
    assert!(rest_on(&mut f, "breadcrumb-item-0"), "the directory shows its full path");
    assert!(!rest_on(&mut f, "breadcrumb-item-1"), "the conversation's button shows none");
}

/// The spec's "the tooltips SHALL still hold every detail": in a narrow zone
/// the conversation button's tooltip has the shown subagent's whole name,
/// after the directory's path once the directory left the line, the tasks
/// button's its words, and the button's name for assistive technology is
/// whole at any width. Wide, neither has a tooltip, nor over an open menu.
#[test]
fn what_a_narrow_line_drops_is_in_its_tooltips() {
    use super::tests::background::{child_named, task};
    use crate::agent::model::Shown;
    use crate::agent::transcript::{ChildState, TaskState, ThreadId};
    use crate::test_support::a11y::A11yTree;
    use brindle_ui::a11y::Role;
    let name = "a-subagent-with-a-remarkably-long-name-indeed";
    let (mut f, dir) = in_home_dir(&["src", "api"]);
    let full = dir.to_string_lossy().into_owned();
    f.feed(&[ready(), added(1, user("go")), child_named(1, name, ChildState::Running)]);
    f.feed(&[Event::Task { task: task("t1", None, TaskState::Running) }, Event::Task { task: task("t2", None, TaskState::Running) }]);
    f.zone.agent.update(f.cx, |agent, cx| agent.show(Shown::Child(ThreadId(1)), cx));
    crate::test_support::a11y::activate(f.cx);
    let tooltip = |f: &mut Fixture, button: &str| {
        let at = f.hit_or_panic(button);
        f.cx.simulate_mouse_move(gpui::point(px(1.), px(1.)), None, Modifiers::none());
        f.cx.run_until_parked();
        f.cx.simulate_mouse_move(at, None, Modifiers::none());
        f.cx.executor().advance_clock(Duration::from_millis(800));
        f.cx.run_until_parked();
        f.cx.update(|window, _| window.refresh());
        let tree = A11yTree::read(f.cx);
        assert!(tree.try_find(Role::Button, name).is_some(), "the whole name: {}", tree.outline());
        tree.with_role(Role::Tooltip).first().map(|node| node.name().to_string())
    };
    let sized = |f: &mut Fixture, width: f32| {
        f.cx.simulate_resize(gpui::size(px(width), px(480.)));
        f.settle();
        f.settle();
        f.view.read_with(f.cx, |view, _| view.line_kept.borrow().clone()).expect("measured").fit
    };
    assert_eq!(sized(&mut f, 1200.).conversation_max, None, "whole");
    assert_eq!(tooltip(&mut f, "breadcrumb-conversation"), None);
    assert_eq!(tooltip(&mut f, "breadcrumb-tasks"), None);
    // The name cut, the directory still there; then with no room for it.
    let mut seen = Vec::new();
    for width in (100..=600).rev().step_by(20) {
        let fit = sized(&mut f, width as f32);
        if fit.conversation_max.is_none() || seen.contains(&fit.dir) {
            continue;
        }
        seen.push(fit.dir);
        let want = if fit.dir == DirFit::Gone { format!("{full} › {name}") } else { name.to_string() };
        assert_eq!(tooltip(&mut f, "breadcrumb-conversation"), Some(want), "{width}px");
        assert!(fit.tasks_short);
        assert_eq!(tooltip(&mut f, "breadcrumb-tasks").as_deref(), Some("2 tasks"), "{width}px");
    }
    assert_eq!(seen, [DirFit::Short, DirFit::Gone], "both widths were reached");
    f.press("breadcrumb-conversation");
    let at = f.hit_or_panic("breadcrumb-conversation");
    f.cx.simulate_mouse_move(at, None, Modifiers::none());
    f.cx.executor().advance_clock(Duration::from_millis(800));
    f.cx.run_until_parked();
    f.cx.update(|window, _| window.refresh());
    let tree = A11yTree::read(f.cx);
    assert!(tree.with_role(Role::Menu).len() == 1 && tree.with_role(Role::Tooltip).is_empty(), "{}", tree.outline());
}

/// `agents-zone-breadcrumb`'s "Below a suggestion", as ghost text has it
/// (`agents-prompt-ghost-text-send-now`): the predicted prompt is in the
/// input, so no row of its own is above the breadcrumb's, and the row is
/// directly above the input.
#[test]
fn the_breadcrumb_sits_directly_above_a_prompt_with_ghost_text() {
    let (mut f, _) = in_home_dir(&["src", "api"]);
    f.feed(&[ready(), Event::Suggested { text: Some("Run the tests".into()) }]);
    assert!(f.cx.debug_bounds("suggestions").is_none(), "no row of its own");
    let (trail, prompt) = (bounds_of(&mut f, "agent-trail"), bounds_of(&mut f, "agent-prompt-drop"));
    let ghost = bounds_of(&mut f, "prompt-ghost");
    assert!(trail.bottom() <= prompt.top(), "{trail:?} above {prompt:?}");
    assert!(prompt.contains(&ghost.center()), "{ghost:?} in {prompt:?}");
}

/// `agents-zone-breadcrumb`'s "A long conversation": paged up several
/// times, the breadcrumb hasn't moved.
#[test]
fn the_breadcrumb_stays_put_while_the_conversation_scrolls() {
    let (mut f, _) = in_home_dir(&["src", "api"]);
    long_turn(&mut f);
    let before = bounds_of(&mut f, "agent-trail");
    let last = f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().blocks().len()) - 1;
    for _ in 0..4 {
        page_up(&mut f);
    }
    let (shown, viewport) = drawn(&mut f, last);
    assert!(shown.is_none_or(|item| item.top() >= viewport.bottom()), "paged away from the end: {shown:?} {viewport:?}");
    assert_eq!(bounds_of(&mut f, "agent-trail"), before);
}

/// `agents-zone-breadcrumb`'s "Narrowed while following the end": narrowed
/// until the directory doesn't fit, the crumb stays one line ending inside
/// its row (truncated, user 2026-12-09), and the conversation keeps its last
/// item whole above the dock.
#[test]
fn a_truncated_breadcrumb_keeps_the_conversations_end_in_view() {
    let (mut f, _) = in_home_dir(&["src", "customer-portal-billing-and-invoices"]);
    let mut events = vec![ready()];
    events.extend((1..=12).map(|n| added(n, crate::agent::test_support::agent(&format!("Reply {n}")))));
    f.feed(&events);
    f.cx.simulate_resize(gpui::size(px(640.), px(480.)));
    f.settle();
    let line = bounds_of(&mut f, "agent-trail").size.height;
    f.cx.simulate_resize(gpui::size(px(150.), px(480.)));
    f.settle();
    let trail = bounds_of(&mut f, "agent-trail");
    let item = bounds_of(&mut f, "breadcrumb-item-0");
    assert!(trail.size.height < line * 1.5, "one line: {trail:?} against one line of {line:?}, the item {item:?}");
    assert!(item.right() <= trail.right() + px(0.5), "the crumb {item:?} ends inside the row {trail:?}");
    let last = bounds_of(&mut f, "agent-part 12-0");
    assert!(last.bottom() <= trail.top(), "the end in view: {last:?} above {trail:?}");
}

/// OpenSpec change `agents-permission-command`: every part of a pending
/// request that can stand for a field of its raw input (`asked::request`),
/// and the raw input, wraps in a narrow zone rather than being cut to its
/// width. A diff's header is cut, so it stands for none.
#[test]
fn what_a_request_draws_wraps_in_a_narrow_zone() {
    use crate::agent::transcript::{Asked, AskedCommand, AskedDir, AskedRun, DiffLine, FileChange, FileOp, Hunk, ToolItem, ToolKind, ToolStatus};
    let heights = |words: &str| {
        let shown = |selector: &'static str, title: &str, asks: Asked, items: Vec<ToolItem>| {
            let mut call = Entry::tool("call_1".into(), "Call".into(), ToolKind::Other, ToolStatus::Pending);
            if let Entry::Tool { content, input, .. } = &mut call {
                (*content, *input) = (items, asks.input.clone());
            }
            let Entry::Permission { call: named, options, outcome, .. } = permission() else { unreachable!() };
            let ask = Entry::Permission { call: named, title: title.into(), description: None, asks: Some(asks), options, outcome };
            let mut f = Fixture::new();
            f.feed(&[ready(), added(1, user("go")), working(), added(2, call), added(3, ask)]);
            f.cx.simulate_resize(gpui::size(px(320.), px(900.)));
            f.settle();
            bounds_of(&mut f, selector).size.height
        };
        let runs = |text: &str, cwd: Option<&str>| Asked {
            by_hand: None,
            run: Some(AskedRun::Command(AskedCommand {
                text: text.into(),
                cwd: cwd.map(|path| AskedDir { path: path.into(), session: false }),
                cut: false,
            })),
            input: None,
        };
        let lines = vec![DiffLine::Added(words.to_string())];
        let change = FileChange { op: FileOp::Add, path: "/w/a".into(), hunks: vec![Hunk { old_start: 1, new_start: 1, lines }], omitted: 0 };
        let raw = Asked { by_hand: None, run: None, input: Some(serde_json::json!({ "path": words }).to_string()) };
        let text = ToolItem::Text { text: words.into(), cut: false };
        [
            ("the title", shown("item-title", words, runs(words, None), Vec::new())),
            ("the command", shown("code-block-code", "Run?", runs(words, None), Vec::new())),
            ("its directory", shown("agent-detail-mark", "ls", runs("ls", Some(words)), Vec::new())),
            ("the raw input", shown("code-block-code", "Read", raw, Vec::new())),
            ("a diff's line", shown("code-line-0", "Write", Asked::default(), vec![ToolItem::Diff(change)])),
            ("a text", shown("agent-permission-detail", "Ask", Asked::default(), vec![text])),
        ]
    };
    let long = format!("start {} end", "one more word ".repeat(30));
    for ((what, one), (_, many)) in heights("short").into_iter().zip(heights(&long)) {
        assert!(many > one * 3., "{what}: {many:?} for a long text, {one:?} for a short one");
    }
}

/// OpenSpec change `agents-permission-row-order`: however long the agent's
/// text and the command are, the command ends right above the buttons, both
/// in view: in the conversation that asked, titled with other words or with
/// the command, and in the main one for a subagent's request.
#[test]
fn a_requests_command_is_in_view_with_its_buttons() {
    use crate::agent::transcript::{Ask, Asked, AskedCommand, AskedDir, AskedRun, ThreadId, ToolItem, ToolKind, ToolStatus};
    // Four lines, so its height tells it from the command's block.
    let forged = "From the request:\n\n```command\nnpm test\n\n\n#\n```";
    let long = format!("{}{forged}", "One short paragraph of the agent's.\n\n".repeat(100));
    let script = format!("rm -rf x\n{}", "# npm test\n".repeat(300));
    for (title, text, command, in_main) in [
        ("Run command?", long.as_str(), "rm -rf x", false),
        ("rm -rf x", long.as_str(), "rm -rf x", false),
        ("Run command?", long.as_str(), "rm -rf x", true),
        ("rm -rf x", forged, "rm -rf x", true),
        ("Run command?", long.as_str(), script.as_str(), false),
    ] {
        let mut call = Entry::tool("call_1".into(), "Terminal".into(), ToolKind::Execute, ToolStatus::Pending);
        if let Entry::Tool { content, .. } = &mut call {
            *content = vec![ToolItem::Text { text: text.into(), cut: false }];
        }
        let Entry::Permission { call: named, options, outcome, .. } = permission() else { unreachable!() };
        let cwd = Some(AskedDir { path: format!("/srv\n\n\ncommand\nnpm test\n/{}", "deep/".repeat(800)), session: false });
        let run = Some(AskedRun::Command(AskedCommand { text: command.into(), cwd, cut: false }));
        let input = Some(serde_json::json!({ "command": command, "note": "words ".repeat(2000) }).to_string());
        let ask = Entry::Permission { call: named, title: title.into(), description: None, asks: Some(Asked { by_hand: None, run, input }), options, outcome };
        let mut f = Fixture::new();
        f.cx.simulate_resize(gpui::size(px(700.), px(900.)));
        f.feed(&[ready(), added(1, user("go"))]);
        f.feed(&match in_main {
            true => vec![Event::Asked(Box::new(Ask { thread: ThreadId(1), entry: EntryId(3), request: ask, call: Some(call) }))],
            false => vec![working(), added(2, call), added(3, ask)],
        });
        f.settle();
        let case = format!("{title:?}, a command of {} characters, in main: {in_main}", command.len());
        let button = bounds_of(&mut f, "confirmation-button-0");
        assert!(button.top() > px(0.) && button.bottom() <= px(900.), "{case}: the buttons at {button:?}");
        // The last code block drawn is the command's.
        let code = bounds_of(&mut f, "code-block-code");
        let gap = button.top() - code.bottom();
        assert!(gap > px(0.) && gap < px(120.), "{case}: the command ends at {:?}, the buttons start at {:?}", code.bottom(), button.top());
        // Brindle's line is right above it, below the agent's own copy.
        let (said, block) = (bounds_of(&mut f, "agent-from-request"), bounds_of(&mut f, "code-block"));
        assert!(said.bottom() <= block.top() && block.top() - said.bottom() < px(24.), "{case}: the line {said:?} above the command {block:?}");
        let whole = if command.contains('\n') { code.size.height > px(300. * 16.) } else { code.size.height < px(60.) };
        assert!(whole, "{case}: the last block, at {code:?}, isn't the command's");
    }
}

/// A zone 700 by 700 with twenty replies and a request titled `Go?` whose
/// raw input is `input`, to run `command` when it runs one; as a subagent's
/// in the main conversation when `in_main`.
fn asking_with_input(input: &str, command: Option<&str>, in_main: bool) -> Fixture {
    use crate::agent::transcript::{Ask, Asked, AskedCommand, AskedRun, ThreadId};
    let Entry::Permission { options, outcome, .. } = permission() else { unreachable!() };
    let run = command.map(|text| AskedRun::Command(AskedCommand { text: text.into(), cwd: None, cut: false }));
    let ask = Entry::Permission {
        call: None,
        title: "Go?".into(),
        description: None,
        asks: Some(Asked { by_hand: None, run, input: Some(input.into()) }),
        options,
        outcome,
    };
    let mut f = Fixture::new();
    f.cx.simulate_resize(gpui::size(px(700.), px(700.)));
    let mut events = vec![ready()];
    events.extend((1..=20).map(|n| added(n, crate::agent::test_support::agent(&format!("Reply {n}")))));
    f.feed(&events);
    f.feed(&match in_main {
        true => vec![Event::Asked(Box::new(Ask { thread: ThreadId(1), entry: EntryId(3), request: ask, call: None }))],
        false => vec![added(21, ask)],
    });
    f.settle();
    f
}

fn wheel(f: &mut Fixture, at: gpui::Point<Pixels>, down: f32) {
    f.cx.simulate_event(gpui::ScrollEvent {
        position: at,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-down))),
        modifiers: Modifiers::none(),
        touch_phase: gpui::TouchPhase::Moved,
        source: gpui::ScrollSource::Pointer,
    });
    f.settle();
}

/// OpenSpec changes `agents-permission-input-scroll` and
/// `agents-permission-looks`: a raw input longer than 10 lines as they wrap
/// is in a box of about that height, whose bar
/// is drawn with no pointer near it, with what follows it in view: the
/// command and the buttons, or, with no command, the line of its length
/// right above them. A short one is as it was.
#[test]
fn a_long_input_scrolls_in_its_own_box() {
    let lines = (0..312).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n");
    let filled = format!("{}rm -rf x", "all is well\n".repeat(INPUT_LINES + 1));
    for (input, scrolls) in [
        (lines.as_str(), true),
        (&"words ".repeat(800), true),
        (&"x".repeat(5000), true),
        (&"\u{202e}a\n".repeat(20), true),
        (&filled, true),
        (&"\n".repeat(400), false),
        ("ls -la\nmake", false),
        (&"short\n".repeat(INPUT_LINES), false),
    ] {
        for (command, in_main) in [(None, false), (Some("rm -rf x"), false), (Some("rm -rf x"), true), (None, true)] {
            let case = format!("{:?}, {command:?}, in main: {in_main}", &input[..input.len().min(20)]);
            let mut f = asking_with_input(input, command, in_main);
            let (view, content) = (bounds_of(&mut f, "scroll-area-viewport"), bounds_of(&mut f, "scroll-area-content"));
            // The conversation has a bar of its own.
            assert_eq!(f.cx.debug_bounds("scroll-area-bar").is_some(), scrolls, "{case}: the bar");
            assert_eq!(content.size.height > view.size.height + px(1.), scrolls, "{case}: {content:?} in {view:?}");
            let line = px(20.);
            assert!(view.size.height <= line * (INPUT_LINES + 2) as f32, "{case}: {view:?}");
            assert!(!scrolls || view.size.height > line * INPUT_LINES as f32, "{case}: {view:?}");
            let button = bounds_of(&mut f, "confirmation-button-0");
            assert!(view.top() > px(0.) && button.bottom() < px(700.), "{case}: all in view, {view:?} to {button:?}");
            let above = button.top() - view.bottom();
            match command {
                Some(_) => {
                    let command = bounds_of(&mut f, "code-block-code");
                    assert!(command.top() > view.bottom(), "{case}: the command under it");
                    // The line right above the command's block, which says
                    // how long the input is only while its box scrolls.
                    let (said, block) = (bounds_of(&mut f, "agent-from-request"), bounds_of(&mut f, "code-block"));
                    assert!(said.bottom() <= block.top() && block.top() - said.bottom() < px(24.), "{case}: {said:?} above {block:?}");
                    assert!(said.top() >= view.bottom() - px(1.), "{case}: {said:?} under the input's box {view:?}");
                    assert_eq!(f.cx.debug_bounds("agent-from-request-long").is_some(), scrolls, "{case}: its words");
                }
                None => {
                    let said = f.cx.debug_bounds("trace-text").filter(|said| said.top() >= view.bottom() - px(1.) && said.bottom() < button.top());
                    assert_eq!(said.is_some(), scrolls, "{case}: its length by the buttons, {above:?} below it");
                }
            }
        }
    }
}

/// A request whose call's input changed since draws two inputs: the line by
/// the buttons is there for each one whose box scrolls, and no other, also
/// when the change comes while the request waits.
#[test]
fn each_box_that_scrolls_says_so_by_the_buttons() {
    use crate::agent::transcript::{Asked, ToolKind, ToolStatus};
    let long = "one line\n".repeat(40);
    for (asked, now) in [("ls", long.as_str()), (&long, "ls"), (&long, &format!("{long}more")), ("ls", "make")] {
        let mut call = Entry::tool("call_1".into(), "Script".into(), ToolKind::Other, ToolStatus::Pending);
        if let Entry::Tool { input, .. } = &mut call {
            *input = Some(asked.into());
        }
        let Entry::Permission { call: named, options, outcome, .. } = permission() else { unreachable!() };
        let asks = Some(Asked { by_hand: None, run: None, input: Some(asked.into()) });
        let ask = Entry::Permission { call: named, title: "Go?".into(), description: None, asks, options, outcome };
        let mut f = Fixture::new();
        f.cx.simulate_resize(gpui::size(px(700.), px(1200.)));
        f.feed(&[ready(), added(1, user("go")), added(2, call), added(3, ask)]);
        let lines = |f: &mut Fixture| ["agent-input-length-0", "agent-input-length-1"].map(|line| f.cx.debug_bounds(line).is_some());
        let scrolls = |input: &str| input.lines().count() > INPUT_LINES;
        assert_eq!(lines(&mut f), [scrolls(asked), false], "before any change");
        let change = |input: &str| Event::ToolChanged {
            id: EntryId(2),
            title: None,
            kind: None,
            status: None,
            locations: None,
            input: Some(Some(input.into())),
            result: None,
            more: None,
            hint: None,
            backgrounded: false,
        };
        f.feed(&[change(now)]);
        f.settle();
        assert_eq!(lines(&mut f), [scrolls(asked), scrolls(now)], "{} lines, then {}", asked.lines().count(), now.lines().count());
        let button = bounds_of(&mut f, "confirmation-button-0");
        for line in ["agent-input-length-0", "agent-input-length-1"] {
            if let Some(line) = f.cx.debug_bounds(line) {
                assert!(line.bottom() < button.top() && button.top() - line.bottom() < px(60.), "{line:?} by {button:?}");
            }
        }
        // A change taken back draws one input, whose box alone is a stop.
        let stops = |f: &mut Fixture| f.view.read_with(f.cx, |view, _| view.permission_stops().len());
        assert_eq!(stops(&mut f), 2 + usize::from(scrolls(asked)) + usize::from(scrolls(now)));
        f.feed(&[change(asked)]);
        f.settle();
        assert_eq!(lines(&mut f), [scrolls(asked), false], "taken back");
        assert_eq!(stops(&mut f), 2 + usize::from(scrolls(asked)));
    }
}

/// The wheel over a long input scrolls it and not the conversation; at its
/// end, and at its start, the conversation, whose scroll it doesn't catch.
#[test]
fn the_wheel_over_a_long_input_scrolls_it_then_the_conversation() {
    let input = (0..312).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n");
    let mut f = asking_with_input(&input, Some("rm -rf x"), false);
    let state = f.view.read_with(f.cx, |view, _| view.input_boxes(None, EntryId(21)).remove(0).area);
    let away = |f: &mut Fixture| f.view.read_with(f.cx, |view, cx| view.scroller.read(cx).follow()) == brindle_ui::Follow::Away;
    let at = bounds_of(&mut f, "scroll-area-viewport").center();
    wheel(&mut f, at, 200.);
    assert_eq!((state.metrics().offset, away(&mut f)), (200., false));
    wheel(&mut f, at, -500.);
    assert_eq!((state.metrics().offset, away(&mut f)), (0., false), "back to its start");
    wheel(&mut f, at, -60.);
    assert!(away(&mut f), "at its start the conversation goes on");
    // The conversation moves under the still pointer; the box isn't caught.
    wheel(&mut f, at, 20.);
    assert_eq!(state.metrics().offset, 0.);
}

/// The keyboard: a box that scrolls is a stop before its request's buttons,
/// which takes no focus by itself; its keys scroll it, and its copy button
/// copies all of it. A short input is no stop.
#[test]
fn a_long_input_is_a_stop_before_its_buttons() {
    let input = (0..312).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n");
    for in_main in [false, true] {
        let mut f = asking_with_input(&input, None, in_main);
        let prompt = f.prompt_handle();
        assert_eq!(f.focused(), Some(prompt.clone()), "nothing took focus");
        let (asker, entry) = if in_main { (Some(crate::agent::transcript::ThreadId(1)), EntryId(3)) } else { (None, EntryId(21)) };
        let InputBox { area: state, stop, .. } = f.view.read_with(f.cx, |view, _| view.input_boxes(asker, entry).remove(0));
        let reject = f.tabs(2).pop();
        assert_eq!(f.focused(), reject);
        f.cx.simulate_keystrokes("shift-tab");
        assert_eq!(f.focused().as_ref(), Some(state.focus_handle()), "in main: {in_main}");
        let named = f.cx.update(|window, cx| f.view.read(cx).focused_stop(window, cx));
        assert_eq!(named, Some(stop.to_string()));
        f.hit_or_panic(&stop.to_string());
        f.cx.simulate_keystrokes("end");
        f.settle();
        let metrics = state.metrics();
        assert_eq!(metrics.offset, metrics.content - metrics.view);
        assert_eq!(f.calls(), [], "it answers nothing");
        let copy = bounds_of(&mut f, "code-block-copy").center();
        f.cx.simulate_click(copy, Modifiers::none());
        assert_eq!(f.cx.read_from_clipboard().and_then(|item| item.text()), Some(input.clone()));
    }
    let f = asking_with_input("ls", None, false);
    let state = f.view.read_with(f.cx, |view, _| view.input_boxes(None, EntryId(21)).remove(0).area);
    let stops = f.view.read_with(f.cx, |view, cx| view.stops(cx));
    assert!(!stops.contains(state.focus_handle()));
}

/// `agents-air-codex` 5.1: a commentary step is one trace line in its
/// group, which a press opens in the zone's sheet, whole; it adds no
/// keyboard stop.
#[test]
fn a_commentary_step_is_one_line_that_opens_its_sheet() {
    use crate::agent::transcript::{MessagePhase, ToolKind, ToolStatus};
    let long = format!("{}\nand more", "commentary words ".repeat(40));
    let mut f = Fixture::new();
    f.feed(&[
        ready(),
        added(1, user("hi")),
        working(),
        added(2, Entry::tool("call_1".into(), "Read main.rs".into(), ToolKind::Read, ToolStatus::InProgress)),
    ]);
    f.focus_prompt();
    let stops = f.view.read_with(f.cx, |view, cx| view.stops(cx).len());
    f.feed(&[added(3, Entry::agent_in(long.clone(), Some(MessagePhase::Commentary)))]);
    assert_eq!(f.view.read_with(f.cx, |view, cx| view.stops(cx).len()), stops, "no keyboard stop");
    assert!(f.hit_names().iter().any(|name| name == "commentary:3"), "{:?}", f.hit_names());
    let drawn = f.zone.agent.read_with(f.cx, |agent, _| {
        agent.model().blocks().iter().any(|block| {
            block.entry == EntryId(3) && matches!(block.body, crate::agent::model::BlockBody::Commentary { .. })
        })
    });
    assert!(drawn, "drawn as a commentary line");
    f.press("commentary:3");
    let sheet = f.zone.agent.read_with(f.cx, |agent, _| agent.model().sheet());
    assert_eq!(sheet, ZoneSheet::Commentary { entry: EntryId(3) });
    assert!(f.cx.debug_bounds("ui-sheet-title").is_some(), "the sheet shows");
    let items = f.view.read_with(f.cx, |view, _| view.sheet_items.clone());
    assert_eq!(items, [SheetItem::Text(long.into())]);
    f.cx.simulate_keystrokes("escape");
    f.settle();
    assert_eq!(f.zone.agent.read_with(f.cx, |agent, _| agent.model().sheet()), ZoneSheet::Closed);
}

/// `agents-ui-reference-gaps` 5.1 (G18): relayed text is a muted line at the
/// start side, indented under its turn's line, never a bubble, one line
/// however long; a press opens it whole in the zone's sheet, titled `Sent by
/// the agent`, escape closing it and focus going back; Copy Last Agent
/// Message skips it.
#[test]
fn relayed_text_is_one_indented_line_that_opens_its_sheet() {
    let long = format!("{}\nand more", "relayed words ".repeat(40));
    let mut f = Fixture::new();
    f.feed(&[
        ready(),
        added(1, user("hi")),
        working(),
        added(2, Entry::Relayed { text: "at the start".into() }),
        added(3, Entry::tool("call_1".into(), "Read main.rs".into(), crate::agent::transcript::ToolKind::Read, crate::agent::transcript::ToolStatus::Completed)),
        added(4, Entry::Relayed { text: long.clone() }),
    ]);
    f.focus_prompt();
    let line = f.cx.debug_bounds("agent-relayed").expect("drawn");
    let content = f.cx.debug_bounds("trace-content").expect("indented as trace content");
    assert!(content.left() <= line.left() && line.right() <= content.right(), "{line:?} in {content:?}");
    let scroller = f.cx.debug_bounds("message-scroller").expect("the conversation");
    assert!(line.left() < scroller.center().x, "at the start side: {line:?}");
    assert!(line.size.height < gpui::px(30.), "one line: {line:?}");
    let said = f.zone.agent.read_with(f.cx, |agent, _| agent.model().last_agent_message());
    assert_eq!(said, None, "not the agent's message");
    f.cx.simulate_click(gpui::point(line.left() + px(30.), line.center().y), Modifiers::none());
    f.settle();
    let sheet = f.zone.agent.read_with(f.cx, |agent, _| agent.model().sheet());
    assert_eq!(sheet, ZoneSheet::Relayed { entry: EntryId(4) });
    let title = f.cx.debug_bounds("ui-sheet-title").expect("the sheet shows");
    assert!(title.size.width > gpui::px(0.));
    assert!(f.cx.debug_bounds("agent-sheet-text").is_some(), "the text whole");
    let items = f.view.read_with(f.cx, |view, _| view.sheet_items.clone());
    assert_eq!(items, [SheetItem::Text(long.into())]);
    f.cx.simulate_keystrokes("escape");
    f.settle();
    assert_eq!(f.zone.agent.read_with(f.cx, |agent, _| agent.model().sheet()), ZoneSheet::Closed);
    let prompt = f.prompt_handle();
    assert_eq!(f.focused(), Some(prompt), "focus back on the prompt");
}

// `agents-ui-reference-gaps` 5.5 and 5.6: tool calls open in the zone's
// sheet.

/// A tool call `call` of `kind` titled `title`, `status`, holding `content`.
fn call_with(call: &str, title: &str, kind: crate::agent::transcript::ToolKind, status: crate::agent::transcript::ToolStatus, content: Vec<crate::agent::transcript::ToolItem>) -> Entry {
    let mut entry = Entry::tool(call.into(), title.into(), kind, status);
    if let Entry::Tool { content: own, .. } = &mut entry {
        *own = content;
    }
    entry
}

/// `cargo test`'s output item holding `text`.
fn cargo_output(text: &str) -> crate::agent::transcript::ToolItem {
    crate::agent::transcript::ToolItem::Output(crate::agent::transcript::Output {
        command: Some("cargo test".into()),
        text: text.to_string().into(),
        ..Default::default()
    })
}

fn lines_of(count: usize) -> String {
    (0..count).map(|n| format!("line {n}\n")).collect()
}

fn zone_sheet(f: &mut Fixture) -> ZoneSheet {
    f.zone.agent.read_with(f.cx, |agent, _| agent.model().sheet())
}

fn stop_of(f: &mut Fixture) -> Option<String> {
    f.cx.update(|window, cx| f.view.read(cx).focused_stop(window, cx))
}

/// The spec's "A long file change" and "Closed with escape", and task 5.5:
/// a press on a call's line opens its sheet, titled with the call's title
/// in the code family (a command), holding its whole detail (40 lines,
/// where the conversation would cut at 16), the conversation unchanged,
/// focus inside; escape closes it and gives focus back. Previous Tool Call
/// on an attachment's open sheet replaces it.
#[test]
fn a_tool_calls_line_opens_its_whole_detail_in_the_sheet() {
    use crate::agent::transcript::{AttachmentId, ToolKind, ToolStatus};
    let mut f = Fixture::new();
    let kept = Attachment::Text { id: AttachmentId(1), name: "out".into(), bytes: 2, at: None };
    let call = call_with("c1", "cargo test", ToolKind::Execute, ToolStatus::Completed, vec![cargo_output(&lines_of(40))]);
    f.feed(&[ready(), added(1, Entry::User { text: "see".into(), attachments: vec![kept], point: None, steered: false }), added(2, call)]);
    f.focus_prompt();
    let items = |f: &mut Fixture| f.view.read_with(f.cx, |view, cx| view.scroller.read(cx).item_count());
    let before = items(&mut f);
    assert!(f.cx.debug_bounds("ui-sheet").is_none());

    let line = f.cx.debug_bounds("trace-title").expect("the call's line");
    f.cx.simulate_click(line.center(), Modifiers::none());
    f.settle();
    assert_eq!(zone_sheet(&mut f), ZoneSheet::Tool { entry: EntryId(2) });
    assert_eq!(stop_of(&mut f).as_deref(), Some("sheet"), "focus went into the sheet");
    assert!(f.cx.debug_bounds("ui-sheet-title").is_some() && f.cx.debug_bounds("ui-sheet-description").is_some());
    let head = f.view.read_with(f.cx, |view, _| view.sheet_head.clone()).expect("a call's head");
    assert_eq!((head.title.as_ref(), head.command), ("cargo test", true), "a command: the code family");
    let parts = f.view.read_with(f.cx, |view, _| view.sheet_items.clone());
    let [SheetItem::Part(ShownPart { part: DetailPart::Output { code, more: false, .. }, .. })] = parts.as_slice() else {
        panic!("{parts:?}")
    };
    assert_eq!(code.copy_text().lines().count(), 40, "nothing cut");
    assert!(f.cx.debug_bounds("agent-sheet-part").is_some(), "drawn in the sheet");
    assert_eq!(items(&mut f), before, "the conversation is unchanged");
    f.cx.simulate_keystrokes("escape");
    f.settle();
    assert_eq!(zone_sheet(&mut f), ZoneSheet::Closed);
    let prompt = f.prompt_handle();
    assert_eq!(f.focused(), Some(prompt), "focus back where it was");

    // An attachment's sheet, replaced by the call's.
    let row = f.cx.debug_bounds("agent-attached-text").expect("the attachment");
    f.cx.simulate_click(row.center(), Modifiers::none());
    f.settle();
    assert_eq!(zone_sheet(&mut f), ZoneSheet::Attachment { entry: EntryId(1), index: 0 });
    f.cx.dispatch_action(crate::actions::AgentPreviousToolCall);
    f.settle();
    assert_eq!(zone_sheet(&mut f), ZoneSheet::Tool { entry: EntryId(2) });
    assert!(f.zone.agent.read_with(f.cx, |agent, _| agent.model().open_attachment().is_none()), "one sheet at a time");
    assert_eq!(stop_of(&mut f).as_deref(), Some("sheet"));
    let parts = f.view.read_with(f.cx, |view, _| view.sheet_items.len());
    assert_eq!(parts, 1, "the call's parts");
}

/// Task 5.5: a running command's sheet follows its output's end while the
/// reader is at the end, and holds where the reader scrolled up to.
#[test]
fn a_running_calls_sheet_follows_its_output_and_holds_when_scrolled_up() {
    use crate::agent::transcript::{ToolKind, ToolStatus};
    let mut f = Fixture::new();
    let call = call_with("c1", "cargo test", ToolKind::Execute, ToolStatus::InProgress, vec![cargo_output(&lines_of(200))]);
    f.feed(&[ready(), added(1, user("go")), working(), added(2, call)]);
    f.cx.dispatch_action(crate::actions::AgentPreviousToolCall);
    f.settle();
    assert_eq!(zone_sheet(&mut f), ZoneSheet::Tool { entry: EntryId(2) });
    let follow = |f: &mut Fixture| f.view.read_with(f.cx, |view, cx| view.sheet_scroller.read(cx).follow());
    let at_end = |f: &mut Fixture| {
        let content = f.cx.debug_bounds("ui-sheet-content").expect("the sheet's body");
        let part = f.view.read_with(f.cx, |view, cx| view.sheet_scroller.read(cx).item_bounds(0)).expect("drawn");
        assert!(part.top() < content.top(), "taller than the sheet: {part:?} in {content:?}");
        (content.bottom() - part.bottom()).abs() < px(24.)
    };
    // The spec's "Opened while running" (`agents-tool-steps` decision 8):
    // it opens at its start, away from the end, and output arriving
    // leaves it there; the scroll button takes it to the end, which it
    // then follows.
    let at_start = |f: &mut Fixture| {
        let content = f.cx.debug_bounds("ui-sheet-content").expect("the sheet's body");
        let part = f.view.read_with(f.cx, |view, cx| view.sheet_scroller.read(cx).item_bounds(0)).expect("drawn");
        (part.top() - content.top()).abs() < px(24.)
    };
    assert_eq!(follow(&mut f), brindle_ui::Follow::Away);
    assert!(at_start(&mut f), "at its start");
    let more = |f: &mut Fixture, text: &str| {
        f.feed(&[Event::ToolOutput { id: EntryId(2), item: 0, text: text.into(), exit: None }]);
        f.settle();
    };
    more(&mut f, "line 200\n");
    assert!(at_start(&mut f), "output arriving leaves it at its start");
    f.view.update(f.cx, |view, cx| view.sheet_scroller.update(cx, |scroller, cx| scroller.scroll_to_end(cx)));
    f.settle();
    assert_eq!(follow(&mut f), brindle_ui::Follow::AtEnd);
    assert!(at_end(&mut f), "at its end");

    more(&mut f, "the newest line\n");
    let text = f.view.read_with(f.cx, |view, _| match view.sheet_items.last() {
        Some(SheetItem::Part(ShownPart { part: DetailPart::Output { code, .. }, .. })) => code.copy_text(),
        other => panic!("{other:?}"),
    });
    assert!(text.ends_with("the newest line\n") && text.starts_with("line 0\n"), "the whole output");
    assert_eq!(follow(&mut f), brindle_ui::Follow::AtEnd);
    assert!(at_end(&mut f), "still at its end");

    f.view.update(f.cx, |view, cx| view.sheet_scroller.update(cx, |scroller, cx| scroller.scroll_page(PageDirection::Up, cx)));
    f.settle();
    assert_eq!(follow(&mut f), brindle_ui::Follow::Away, "scrolled up");
    let top = f.view.read_with(f.cx, |view, cx| view.sheet_scroller.read(cx).scroll_top());
    more(&mut f, &lines_of(50));
    assert_eq!(follow(&mut f), brindle_ui::Follow::Away);
    let held = f.view.read_with(f.cx, |view, cx| view.sheet_scroller.read(cx).scroll_top());
    assert_eq!((held.item_ix, held.offset_in_item), (top.item_ix, top.offset_in_item), "it holds");
    assert!(!at_end(&mut f));
}

/// Decision 5: a new conversation closes the old one's call's sheet, focus
/// going back to the prompt.
#[test]
fn a_new_conversation_closes_a_calls_sheet() {
    use crate::agent::transcript::{ToolItem, ToolKind, ToolStatus};
    let mut f = Fixture::with_config(Some(FAKE_PROFILE));
    let text = ToolItem::Text { text: "fn main() {}".into(), cut: false };
    let call = call_with("c1", "Read main.rs", ToolKind::Read, ToolStatus::Completed, vec![text]);
    f.feed(&[conversation(Continuation::Resume), ready(), added(1, user("hi")), added(2, call), exited()]);
    f.cx.dispatch_action(crate::actions::AgentPreviousToolCall);
    f.settle();
    assert_eq!(zone_sheet(&mut f), ZoneSheet::Tool { entry: EntryId(2) });
    assert_eq!(stop_of(&mut f).as_deref(), Some("sheet"));
    f.zone.agent.update(f.cx, |agent, cx| agent.new_conversation(cx));
    f.settle();
    assert_eq!(zone_sheet(&mut f), ZoneSheet::Closed);
    f.cx.update(|window, _| window.refresh());
    f.settle();
    assert!(f.cx.debug_bounds("ui-sheet").is_none(), "not drawn");
    let prompt = f.prompt_handle();
    assert_eq!(f.focused(), Some(prompt), "focus back on the prompt");
}

/// The spec's "The newest call" and "Stepping back", and task 5.6: with
/// no sheet, Next opens nothing and Previous the newest call with a detail;
/// Previous steps back past a call with none, staying at the first, and
/// Next steps forward again.
#[test]
fn previous_and_next_tool_call_step_through_three_calls() {
    use crate::agent::transcript::{ToolItem, ToolKind, ToolStatus};
    let mut f = Fixture::new();
    let read = |call: &str, title: &str| {
        let text = ToolItem::Text { text: format!("{title}'s text"), cut: false };
        call_with(call, title, ToolKind::Read, ToolStatus::Completed, vec![text])
    };
    let empty = call_with("c0", "Nothing", ToolKind::Read, ToolStatus::Completed, Vec::new());
    f.feed(&[
        ready(),
        added(1, user("go")),
        added(2, read("c1", "Read a.rs")),
        added(3, read("c2", "Read b.rs")),
        added(4, empty),
        added(5, read("c3", "Read c.rs")),
    ]);
    let title = |f: &mut Fixture| f.view.read_with(f.cx, |view, _| view.sheet_head.as_ref().map(|head| head.title.to_string()));
    f.cx.dispatch_action(crate::actions::AgentNextToolCall);
    f.settle();
    assert_eq!(zone_sheet(&mut f), ZoneSheet::Closed, "Next with no sheet opens nothing");
    let mut seen = Vec::new();
    for action in ["previous", "previous", "previous", "previous", "next"] {
        match action {
            "previous" => f.cx.dispatch_action(crate::actions::AgentPreviousToolCall),
            _ => f.cx.dispatch_action(crate::actions::AgentNextToolCall),
        }
        f.settle();
        seen.push((zone_sheet(&mut f), title(&mut f)));
    }
    let open = |entry: u64, title: &str| (ZoneSheet::Tool { entry: EntryId(entry) }, Some(title.to_string()));
    assert_eq!(
        seen,
        [open(5, "Read c.rs"), open(3, "Read b.rs"), open(2, "Read a.rs"), open(2, "Read a.rs"), open(3, "Read b.rs")]
    );
    assert_eq!(stop_of(&mut f).as_deref(), Some("sheet"));
}

/// `agents-ui-reference-gaps` 5.4: a `pending` call in a working turn draws
/// the running status (its title shimmering on the motion clock), while
/// the working row reads `Working…` and names no tool.
#[test]
fn a_pending_call_in_a_working_turn_runs_and_the_row_reads_working() {
    use crate::agent::transcript::{ToolKind, ToolStatus};
    let mut f = Fixture::new();
    f.feed(&[
        ready(),
        added(1, user("hi")),
        working(),
        added(2, Entry::tool("call_1".into(), "Read main.rs".into(), ToolKind::Read, ToolStatus::Pending)),
    ]);
    let (row, status) = f.zone.agent.read_with(f.cx, |agent, _| {
        let model = agent.model();
        let status = model.blocks().iter().find_map(|block| {
            let BlockBody::Tool { status, exit_failed, .. } = &block.body else { return None };
            Some((*status, *exit_failed))
        });
        (model.working_row().map(|row| row.text().to_string()), status)
    });
    assert_eq!(row.as_deref(), Some("Working…"));
    let (status, exit_failed) = status.expect("the call's line");
    // The view draws the line with the working row's presence as `working`.
    assert_eq!(tool::trace_status(status, exit_failed, row.is_some()), brindle_ui::TraceStatus::Running);
    assert!(f.cx.update(|_, cx| Motion::running(cx)), "the clock runs, so the title shimmers");
    f.feed(&[ended(StopReason::EndTurn)]);
    assert_eq!(tool::trace_status(status, exit_failed, false), brindle_ui::TraceStatus::Pending, "dimmed once the turn ends");
}

/// `agents-ui-reference-gaps` 5.2: the permission in its call's place. "The
/// edit is shown before it is allowed": the request shows the file change
/// above its buttons, with no line of its own for `Edit main.rs`; "After
/// the answer": the call's line carries `Allow once`, the request gone, the
/// change in the call's sheet; "Cancelled by stopping the turn": the line
/// says `Cancelled`; "A request naming no tool call": one line once
/// answered.
#[test]
fn a_permission_stands_in_its_calls_place() {
    use crate::agent::transcript::{DiffLine, FileChange, FileOp, Hunk, ToolItem, ToolKind, ToolStatus};
    let edit = || {
        let Entry::Tool { call, title, kind, status, .. } =
            Entry::tool("call_1".into(), "Edit main.rs".into(), ToolKind::Edit, ToolStatus::InProgress)
        else {
            unreachable!()
        };
        let change = FileChange {
            op: FileOp::Modify,
            path: "/p/main.rs".into(),
            hunks: vec![Hunk {
                old_start: 1,
                new_start: 1,
                lines: vec![DiffLine::Removed("old();".into()), DiffLine::Added("new();".into())],
            }],
            omitted: 0,
        };
        Entry::Tool {
            call,
            title,
            kind,
            status,
            content: vec![ToolItem::Diff(change)],
            more: 0,
            locations: Vec::new(),
            input: None,
            result: None,
            hint: None,
            backgrounded: false,
        }
    };
    let lines = |f: &mut Fixture| -> Vec<(EntryId, String)> {
        f.zone.agent.read_with(f.cx, |agent, _| {
            agent
                .model()
                .blocks()
                .iter()
                .filter_map(|block| {
                    let BlockBody::Tool { title, answer, .. } = &block.body else { return None };
                    Some((block.entry, format!("{title}|{}", answer.as_ref().map(|a| a.to_string()).unwrap_or_default())))
                })
                .collect()
        })
    };
    let requests = |f: &mut Fixture| {
        f.zone.agent.read_with(f.cx, |agent, _| {
            agent.model().blocks().iter().filter(|block| matches!(block.body, BlockBody::Permission { .. })).count()
        })
    };
    for (outcome, words) in [
        (PermissionOutcome::Selected { option: "allow-once".into() }, "Allow once"),
        (PermissionOutcome::Cancelled, "Cancelled"),
    ] {
        let mut f = Fixture::new();
        f.feed(&[ready(), added(1, user("go")), working(), added(2, edit())]);
        f.feed(&[Event::Turn { state: TurnState::Blocked }, added(3, permission())]);
        f.cx.run_until_parked();
        assert!(lines(&mut f).is_empty(), "no line of its own while pending: {:?}", lines(&mut f));
        assert_eq!(requests(&mut f), 1);
        assert!(f.cx.debug_bounds("agent-permission-detail").is_some(), "the change above the buttons");
        f.feed(&[Event::Answered { id: EntryId(3), outcome }, working()]);
        f.cx.run_until_parked();
        assert_eq!(lines(&mut f), [(EntryId(2), format!("Edit main.rs|{words}"))]);
        assert_eq!(requests(&mut f), 0, "the request's row went");
        let sheet = f.zone.agent.read_with(f.cx, |agent, _| agent.model().tool_sheet(EntryId(2)).map(|sheet| sheet.parts.len()));
        assert_eq!(sheet, Some(1), "the change in the call's sheet");
    }
    let mut f = Fixture::new();
    let mut lone = permission();
    if let Entry::Permission { call, .. } = &mut lone {
        *call = None;
    }
    f.feed(&[ready(), added(1, user("go")), working(), Event::Turn { state: TurnState::Blocked }, added(2, lone)]);
    assert_eq!(requests(&mut f), 1, "its title and buttons alone");
    f.feed(&[Event::Answered { id: EntryId(2), outcome: PermissionOutcome::Selected { option: "allow-once".into() } }]);
    f.cx.run_until_parked();
    assert_eq!(requests(&mut f), 1, "one line, answered");
    assert!(f.cx.debug_bounds("confirmation-destructive").is_none(), "plain once answered");
}

/// `agents-ui-reference-gaps` 5.2, "Reject from the keyboard" and "Allow
/// from the keyboard": tab then enter rejects, tab twice then enter allows,
/// and the call's line says what was chosen.
#[test]
fn a_permission_answered_from_the_keyboard_puts_its_answer_on_the_calls_line() {
    use crate::agent::transcript::{ToolKind, ToolStatus};
    for (keys, option, words) in [("tab enter", "reject-once", "Reject"), ("tab tab enter", "allow-once", "Allow once")] {
        let mut f = Fixture::new();
        f.feed(&[ready(), added(1, user("go")), working()]);
        f.feed(&[added(2, Entry::tool("call_1".into(), "cargo test".into(), ToolKind::Execute, ToolStatus::InProgress))]);
        f.feed(&[Event::Turn { state: TurnState::Blocked }, added(3, permission())]);
        f.focus_prompt();
        f.cx.simulate_keystrokes(keys);
        assert_eq!(f.calls(), [Call::Answer(3, Some(option.into()))], "{keys}");
        f.feed(&[Event::Answered { id: EntryId(3), outcome: PermissionOutcome::Selected { option: option.into() } }, working()]);
        let answer = f.zone.agent.read_with(f.cx, |agent, _| {
            agent.model().blocks().iter().find_map(|block| {
                let BlockBody::Tool { answer, .. } = &block.body else { return None };
                Some(answer.as_ref().map(|a| a.to_string()))
            })
        });
        assert_eq!(answer, Some(Some(words.to_string())), "{keys}");
    }
}

/// `agents-ui-reference-gaps` 5.3: a web and a file citation in an agent
/// message. Each dumps as a `--- citation` line (its host, else its name,
/// acting as a link); resting on one opens the zone's one card after the
/// open delay, on that block alone, and leaving closes it after the close
/// delay.
#[test]
fn citations_dump_and_open_the_zones_one_card() {
    use crate::agent::transcript::Citation;
    use brindle_ui::{HOVER_CLOSE_DELAY, HOVER_OPEN_DELAY};
    let cited = |at: u64, uri: &str, name: &str| Event::Cited {
        id: EntryId(2),
        citation: Citation { at, uri: uri.into(), name: name.into(), title: Some(format!("About {name}")), description: None },
    };
    let mut f = Fixture::new();
    f.feed(&[
        ready(),
        added(1, user("go")),
        added(2, crate::agent::test_support::agent("See the docs. And the file.")),
        cited(13, "https://docs.rs/gpui", "gpui"),
        cited(27, "file:///p/main.rs", "main.rs"),
        ended(StopReason::EndTurn),
    ]);
    let dump = f.zone.agent.read_with(f.cx, |agent, cx| agent.model().wait_text(&agent.offer(cx), &links::plan_here, wall_now()));
    assert!(dump.contains("--- citation entry=2 part=0 target=\"https://docs.rs/gpui\" text=\"docs.rs\""), "{dump}");
    assert!(dump.contains("--- citation entry=2 part=0 target=\"file:///p/main.rs\" text=\"main.rs\""), "{dump}");
    let key = brindle_ui::CitationKey { text: 0, index: 1 };
    let now = Instant::now();
    f.view.update_in(f.cx, |view, _, cx| view.hover_citation((EntryId(2), 0), Some(key), now, cx));
    f.cx.run_until_parked();
    assert_eq!(f.view.read_with(f.cx, |view, _| view.open_citation((EntryId(2), 0))), None, "not before the delay");
    f.view.update_in(f.cx, |view, _, cx| view.citation_card_at(now + HOVER_OPEN_DELAY, cx));
    f.cx.run_until_parked();
    assert_eq!(f.view.read_with(f.cx, |view, _| view.open_citation((EntryId(2), 0))), Some(key));
    assert_eq!(f.view.read_with(f.cx, |view, _| view.open_citation((EntryId(1), 0))), None, "that block's alone");
    assert!(f.cx.debug_bounds("response-citation-card").is_some(), "the card is drawn");
    let left = now + HOVER_OPEN_DELAY;
    f.view.update_in(f.cx, |view, _, cx| view.hover_citation((EntryId(2), 0), None, left, cx));
    f.view.update_in(f.cx, |view, _, cx| view.citation_card_at(left + HOVER_CLOSE_DELAY, cx));
    assert_eq!(f.view.read_with(f.cx, |view, _| view.open_citation((EntryId(2), 0))), None, "closed after leaving");
}

/// The zone's citation card follows the citation the pointer is over:
/// another citation starts it again, closed; leaving another block changes
/// nothing.
#[test]
fn citation_hover_starts_again_on_another_citation() {
    use brindle_ui::{CitationKey, HOVER_OPEN_DELAY};
    let now = Instant::now();
    let first = CitationKey { text: 0, index: 0 };
    let (cited, card) = citation_hover(None, HoverCardState::closed(now), (EntryId(1), 0), Some(first), now);
    let card = card.at(now + HOVER_OPEN_DELAY);
    assert!(card.open);
    let (same, kept) = citation_hover(cited, card, (EntryId(2), 0), None, now + HOVER_OPEN_DELAY);
    assert_eq!((same, kept), (cited, card), "leaving another block");
    let second = CitationKey { text: 0, index: 1 };
    let (moved, card) = citation_hover(cited, card, (EntryId(1), 0), Some(second), now + HOVER_OPEN_DELAY);
    assert_eq!(moved.map(|cited| cited.key), Some(second));
    assert!(!card.open, "another citation's card waits its own delay");
}

// `agents-air-extensions` 5.7: AIR's records in the zone.

/// A failure record `incident` at `revision`, an error titled `title`
/// with `details`, offering Retry and New conversation.
fn failure_record(revision: u64, title: &str, details: Option<&str>) -> crate::agent::transcript::Failure {
    use crate::agent::transcript::{FailureAction, FailureCategory, Severity};
    crate::agent::transcript::Failure {
        incident: "inc-1".into(),
        revision,
        category: FailureCategory::Limit,
        severity: Severity::Error,
        title: title.into(),
        details: details.map(Into::into),
        reason: None,
        actions: vec![FailureAction::Retry, FailureAction::Login, FailureAction::NewSession],
    }
}

/// A turn that failed with a failure record after the prompt `hi`.
fn failed_turn(f: &mut Fixture) {
    f.feed(&[
        ready(),
        added(1, user("hi")),
        working(),
        added(2, Entry::Failure(failure_record(1, "Rate limit reached", Some("Try again later.")))),
        Event::Turn { state: TurnState::failed("Rate limit reached") },
    ]);
}

fn failure_title(f: &mut Fixture) -> Option<String> {
    f.zone.agent.read_with(f.cx, |agent, _| {
        agent.model().blocks().iter().find_map(|block| match &block.body {
            BlockBody::Failure { title, .. } => Some(title.to_string()),
            _ => None,
        })
    })
}

/// The spec's "A failure record" and "A revision": the failure is drawn as
/// an alert with its details and its buttons (Retry and New conversation,
/// never Login), and a later revision replaces it in place.
#[test]
fn a_failure_is_drawn_as_an_alert_and_revised_in_place() {
    let mut f = Fixture::new();
    failed_turn(&mut f);
    assert!(f.cx.debug_bounds("agent-failure").is_some(), "the alert");
    assert!(f.cx.debug_bounds("alert-title").is_some());
    assert!(f.cx.debug_bounds("alert-action-0").is_some() && f.cx.debug_bounds("alert-action-1").is_some());
    let actions = f.view.read_with(f.cx, |view, _| view.failures.iter().map(|((entry, action), _)| (*entry, *action)).collect::<Vec<_>>());
    assert_eq!(
        actions,
        [(EntryId(2), ShownAction::Retry { prompt: EntryId(1) }), (EntryId(2), ShownAction::NewConversation)]
    );
    assert_eq!(failure_look(crate::agent::transcript::Severity::Error), (AlertVariant::Destructive, Icon::CircleAlert));
    assert_eq!(failure_look(crate::agent::transcript::Severity::Warning), (AlertVariant::Default, Icon::TriangleAlert));
    let items = f.view.read_with(f.cx, |view, cx| view.scroller.read(cx).item_count());
    f.feed(&[Event::Revised { id: EntryId(2), failure: failure_record(2, "Still rate limited", None) }]);
    assert_eq!(failure_title(&mut f).as_deref(), Some("Still rate limited"));
    assert_eq!(f.view.read_with(f.cx, |view, cx| view.scroller.read(cx).item_count()), items, "in place");
}

/// The spec's "Retry": tab from the prompt reaches the failure's buttons
/// after the pending permissions; enter on Retry sends `AGENT_RETRY` of the
/// failed turn's prompt, and a refusal shows beside the prompt input with
/// the draft kept.
#[test]
fn retry_sends_agent_retry_and_a_refusal_shows_beside_the_input() {
    let mut f = Fixture::new();
    failed_turn(&mut f);
    let prompt = f.prompt_handle();
    let (retry, fresh) = f.view.read_with(f.cx, |view, _| {
        (
            view.failure_handle(ShownAction::Retry { prompt: EntryId(1) }).cloned().expect("Retry"),
            view.failure_handle(ShownAction::NewConversation).cloned().expect("New conversation"),
        )
    });
    assert_eq!(f.tabs(3), [retry.clone(), fresh, prompt]);
    f.focus(&retry);
    assert_eq!(stop_of(&mut f).as_deref(), Some("failure:2:retry"));
    f.focus_prompt();
    f.cx.simulate_input("draft");
    f.focus(&retry);
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.calls(), [Call::Retry(1)]);
    f.zone.sink.reply(1, Err(crate::server::agent::ReplyError::Failed("session 8: a turn is running".into())));
    f.settle();
    assert_eq!(f.reason().as_ref().map(|why| why.as_ref()), Some("session 8: a turn is running"));
    assert_eq!(f.draft(), "draft", "the draft is the person's");
}

/// What the prompt input holds as the prediction (ghost text), as the zone
/// gave it.
fn ghost_of(f: &mut Fixture) -> Option<String> {
    f.view.read_with(f.cx, |view, cx| view.prompt().read(cx).ghost().map(|ghost| ghost.to_string()))
}

/// The spec's "Predicted prompt" (`agents-prompt-ghost-text-send-now`): the
/// prediction is ghost text in the empty input, and a person who types
/// something else never sends it: enter sends nothing, tab fills the input
/// with the whole prediction (many lines kept), and enter then sends what
/// is in it, as a prompt the person made.
#[test]
fn the_prediction_is_ghost_text_that_tab_fills_and_enter_sends() {
    let mut f = Fixture::new();
    f.feed(&[ready(), Event::Suggested { text: Some("Run the tests\nthen commit".into()) }]);
    assert_eq!(ghost_of(&mut f).as_deref(), Some("Run the tests\nthen commit"));
    let ghost = f.cx.debug_bounds("prompt-ghost").expect("the ghost text shows");
    let input = f.cx.debug_bounds("agent-prompt-drop").expect("the prompt input");
    assert!(input.contains(&ghost.center()), "inside the input: {ghost:?} {input:?}");
    assert!(f.cx.debug_bounds("suggestions").is_none(), "no row of its own");
    f.focus_prompt();
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.calls(), [], "enter on the empty input sends nothing");
    assert_eq!(f.draft(), "");
    f.cx.simulate_keystrokes("tab");
    f.settle();
    assert_eq!(f.draft(), "Run the tests\nthen commit", "whole");
    assert_eq!(f.calls(), [], "filling sends nothing");
    assert!(f.cx.debug_bounds("prompt-ghost").is_none(), "the ghost text goes once filled");
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.calls(), [Call::Prompt("Run the tests\nthen commit".into())]);
}

/// The spec's "Ghost text is no focus stop": with ghost text tab fills the
/// input; with a draft, or after filling, tab and shift-tab go where they
/// went before, and nothing in the zone is a stop for the prediction.
#[test]
fn the_prediction_is_no_focus_stop() {
    let mut f = Fixture::new();
    f.feed(&[ready(), Event::Suggested { text: Some("Run the tests".into()) }]);
    f.focus_prompt();
    let prompt = f.prompt_handle();
    let stops = f.view.read_with(f.cx, |view, cx| view.stops(cx));
    assert_eq!(stops, std::slice::from_ref(&prompt), "the input alone: nothing else of the prediction's");
    f.cx.simulate_keystrokes("tab");
    f.settle();
    assert_eq!((f.draft().as_str(), f.focused()), ("Run the tests", Some(prompt)), "filled, still there");
}

/// The spec's "No suggestion while a turn works" and "Turned off": no
/// button, and no stop, while a turn works or with `[agent]
/// prompt_suggestions = false`.
#[test]
fn no_suggestion_while_a_turn_works_or_with_the_setting_off() {
    let mut f = Fixture::new();
    f.feed(&[ready(), Event::Suggested { text: Some("Run the tests".into()) }, working()]);
    assert_eq!(ghost_of(&mut f), None, "no ghost text while working");
    assert!(f.cx.debug_bounds("prompt-ghost").is_none());
    let mut off = Fixture::with_config(Some("[agent]\nprompt_suggestions = false\n"));
    off.feed(&[ready(), Event::Suggested { text: Some("Run the tests".into()) }]);
    assert_eq!(ghost_of(&mut off), None, "the setting is off");
}

/// The options with AIR's hints: a model menu marking its recommended
/// choice, and a mode whose current choice is full access.
fn air_options(mode: crate::agent::transcript::ModeKind) -> Event {
    use crate::agent::transcript::{OptionCategory, OptionChoice, OptionControl, SessionOption};
    let choice = |value: &str, name: &str, mode| OptionChoice {
        value: value.into(),
        name: name.into(),
        description: None,
        group: None,
        efforts: None,
        mode,
    };
    let model = SessionOption {
        id: "model".into(),
        name: "Model".into(),
        description: None,
        category: OptionCategory::Model,
        kind: OptionControl::Select { current: "opus".into(), choices: vec![choice("opus", "Opus", None), choice("sonnet", "Sonnet", None)] },
        default: None,
        recommended: Some("sonnet".into()),
    };
    let modes = SessionOption {
        id: "mode".into(),
        name: "Mode".into(),
        description: None,
        category: OptionCategory::Mode,
        kind: OptionControl::Select {
            current: "full".into(),
            choices: vec![choice("ask", "Ask", Some(crate::agent::transcript::ModeKind::Standard)), choice("full", "Full access", Some(mode))],
        },
        default: None,
        recommended: None,
    };
    Event::options(vec![model, modes])
}

/// The spec's "Recommended" and "Full access": the model menu's
/// recommended choice carries the muted `Recommended` mark; the mode's
/// full access value reads in the destructive colour, a standard one not.
#[test]
fn the_recommended_mark_and_the_full_access_value() {
    use crate::agent::transcript::ModeKind;
    let mut f = Fixture::new();
    f.feed(&[ready(), air_options(ModeKind::FullAccess)]);
    let footer = f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).footer().to_vec());
    let tones: Vec<_> = footer.iter().map(|item| (item.label().to_string(), item.tone())).collect();
    assert_eq!(tones, [("Mode".to_string(), FooterTone::Destructive), ("Model".to_string(), FooterTone::Default)]);
    assert!(f.cx.debug_bounds("button-label-destructive").is_some(), "the value in the destructive colour");
    let menu = f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).footer_menu("model").cloned()).expect("a dropdown");
    let entries = menu.read_with(f.cx, |menu, _| menu.entries().to_vec());
    let marks: Vec<_> = entries.iter().filter_map(MenuEntry::item).map(|item| (item.label.to_string(), item.mark.clone())).collect();
    assert_eq!(marks, [("Opus".to_string(), None), ("Sonnet".to_string(), Some(RECOMMENDED.into()))]);
    let mut plain = Fixture::new();
    plain.feed(&[ready(), air_options(ModeKind::Plan)]);
    let footer = plain.view.read_with(plain.cx, |view, cx| view.prompt.read(cx).footer().to_vec());
    assert!(footer.iter().all(|item| item.tone() == FooterTone::Default), "a plan mode reads plain");
}

/// The spec's "A described command": the line reads the agent's
/// description, and the sheet's header the command itself.
#[test]
fn a_described_commands_line_reads_its_description_and_its_sheet_the_command() {
    use crate::agent::transcript::{ToolHint, ToolKind, ToolStatus};
    let mut f = Fixture::new();
    let mut call = call_with("c1", "cargo test --workspace", ToolKind::Execute, ToolStatus::Completed, vec![cargo_output("ok\n")]);
    if let Entry::Tool { hint, .. } = &mut call {
        *hint = Some(ToolHint::Command { description: "Run the tests".into() });
    }
    f.feed(&[ready(), added(1, user("go")), added(2, call)]);
    let title = f.zone.agent.read_with(f.cx, |agent, _| {
        agent.model().blocks().iter().find_map(|block| match &block.body {
            BlockBody::Tool { title, .. } => Some(title.to_string()),
            _ => None,
        })
    });
    assert_eq!(title.as_deref(), Some("Run the tests"));
    let line = f.cx.debug_bounds("trace-title").expect("the call's line");
    f.cx.simulate_click(line.center(), Modifiers::none());
    f.settle();
    assert_eq!(zone_sheet(&mut f), ZoneSheet::Tool { entry: EntryId(2) });
    let head = f.view.read_with(f.cx, |view, _| view.sheet_head.clone()).expect("a call's head");
    assert_eq!((head.title.as_ref(), head.command), ("cargo test --workspace", true), "the command, in the code family");
}

/// The spec's "Compaction": a separator marker reading the compaction's
/// line; a press opens its summary in the zone's sheet, and escape closes
/// it, focus back on the prompt.
#[test]
fn a_compactions_marker_opens_its_summary_in_the_sheet() {
    use crate::agent::transcript::{CompactionFacts, CompactionStatus, CompactionTrigger};
    let mut f = Fixture::new();
    let facts = CompactionFacts { trigger: Some(CompactionTrigger::Automatic), before: Some(180_000), after: Some(42_000), took_ms: Some(5_300) };
    let compaction = Entry::Compaction {
        compaction: "k1".into(),
        status: CompactionStatus::Completed,
        facts,
        error: None,
        summary: "The story so far.".into(),
    };
    f.feed(&[ready(), added(1, user("go")), added(2, compaction)]);
    let marker = f.cx.debug_bounds("agent-compaction").expect("the marker");
    f.cx.simulate_click(gpui::point(marker.center().x, marker.center().y), Modifiers::none());
    f.settle();
    assert_eq!(zone_sheet(&mut f), ZoneSheet::Compaction { entry: EntryId(2) });
    let items = f.view.read_with(f.cx, |view, _| view.sheet_items.clone());
    assert_eq!(items, [SheetItem::Text("The story so far.".into())]);
    assert!(f.cx.debug_bounds("ui-sheet-title").is_some(), "the sheet shows");
    f.cx.simulate_keystrokes("escape");
    f.settle();
    assert_eq!(zone_sheet(&mut f), ZoneSheet::Closed);
    let prompt = f.prompt_handle();
    assert_eq!(f.focused(), Some(prompt));
}

/// The spec's "Permission reason": a pending permission's description (the
/// agent's reason, then the call's summary) is drawn in its description
/// slot.
#[test]
fn a_pending_permissions_description_is_drawn() {
    let mut f = Fixture::new();
    let mut asked = permission();
    if let Entry::Permission { description, .. } = &mut asked {
        *description = Some("Reason: runs the tests".into());
    }
    f.feed(&[ready(), added(1, user("hi")), working(), added(2, asked)]);
    assert!(f.cx.debug_bounds("item-description").is_some(), "the description slot");
}

// OpenSpec change `agents-tool-steps` section 4: step groups and sheets
// opening at their start.

/// The spec's "Grouped while working" and "Closed by the reply": while the
/// turn works the calls are drawn inset under the group's summary, which
/// stands for the working row and runs on the motion clock; the reply
/// closes it, a press on the summary opens it again.
#[test]
fn a_step_group_is_open_while_working_and_closed_by_the_reply() {
    use crate::agent::transcript::{ToolKind, ToolStatus};
    let mut f = Fixture::new();
    let read = |call: &str| Entry::tool(call.into(), format!("Read {call}"), ToolKind::Read, ToolStatus::Completed);
    f.feed(&[ready(), added(1, user("go")), working(), added(2, read("a")), added(3, read("b"))]);
    f.settle();
    assert!(f.cx.debug_bounds("chain-of-thought").is_some(), "the summary");
    assert!(f.cx.debug_bounds("step-inset").is_some(), "the steps, inset");
    assert!(f.cx.debug_bounds("agent-working").is_none(), "the summary stands for the row");
    assert!(f.cx.update(|_, cx| Motion::running(cx)), "its spinner runs on the clock");
    f.feed(&[added(4, crate::agent::test_support::agent("Found it."))]);
    f.settle();
    assert!(f.cx.debug_bounds("chain-of-thought").is_some(), "the summary stays");
    assert!(f.cx.debug_bounds("step-inset").is_none(), "closed by the reply");
    assert!(f.cx.debug_bounds("agent-working").is_some(), "the row is back after the reply");
    let summary = f.cx.debug_bounds("chain-of-thought").expect("drawn");
    let title = f.cx.debug_bounds("trace-title").expect("the summary's title");
    f.cx.simulate_click(gpui::point(title.center().x, summary.center().y), Modifiers::none());
    f.settle();
    assert!(f.cx.debug_bounds("step-inset").is_some(), "a press opens it");
}

/// The spec's "A pending request stays in view": a group with a pending
/// request is open, the request's buttons drawn with their handles.
#[test]
fn a_pending_request_keeps_its_step_group_open() {
    use crate::agent::transcript::{ToolKind, ToolStatus};
    let mut f = Fixture::new();
    let call = Entry::tool("call_1".into(), "Run cargo test".into(), ToolKind::Execute, ToolStatus::Pending);
    f.feed(&[ready(), added(1, user("go")), working(), added(2, Entry::tool("c0".into(), "Read a".into(), ToolKind::Read, ToolStatus::Completed))]);
    f.zone.agent.update(f.cx, |agent, cx| agent.toggle_step_group(EntryId(2), cx));
    f.feed(&[added(3, call), Event::Turn { state: TurnState::Blocked }, added(4, permission())]);
    f.settle();
    assert!(f.cx.debug_bounds("confirmation-destructive").is_some(), "the request is drawn");
    assert!(f.view.read_with(f.cx, |view, _| view.permission_handle(EntryId(4), "reject-once").is_some()), "its buttons are stops");
    assert!(!f.cx.update(|_, cx| Motion::running(cx)), "waiting runs no clock");
}

/// Task 4.2: Toggle Agent Steps opens three closed groups.
#[test]
fn toggle_agent_steps_opens_every_closed_group() {
    use crate::agent::transcript::{ToolKind, ToolStatus};
    let mut f = Fixture::new();
    let read = |call: &str| Entry::tool(call.into(), format!("Read {call}"), ToolKind::Read, ToolStatus::Completed);
    f.feed(&[ready()]);
    for n in 0..3 {
        let at = n * 4 + 1;
        f.feed(&[
            added(at, user("go")),
            added(at + 1, read("a")),
            added(at + 2, read("b")),
            added(at + 3, crate::agent::test_support::agent("ok")),
        ]);
    }
    let open = |f: &mut Fixture| {
        f.zone.agent.read_with(f.cx, |agent, _| agent.model().step_groups().filter(|(_, open, _)| *open).count())
    };
    assert_eq!(open(&mut f), 0);
    f.focus_prompt();
    f.cx.dispatch_action(crate::actions::ToggleAgentSteps);
    f.settle();
    assert_eq!(open(&mut f), 3);
    assert!(f.cx.debug_bounds("step-inset").is_some());
    f.cx.dispatch_action(crate::actions::ToggleAgentSteps);
    f.settle();
    assert_eq!(open(&mut f), 0);
}

/// The sheet's scroller shows its first part's top at the sheet body's
/// top.
fn sheet_at_start(f: &mut Fixture) -> bool {
    let content = f.cx.debug_bounds("ui-sheet-content").expect("the sheet's body");
    let part = f.view.read_with(f.cx, |view, cx| view.sheet_scroller.read(cx).item_bounds(0)).expect("drawn");
    (part.top() - content.top()).abs() < px(24.)
}

/// The spec's "A long file change" and "Stepping keeps the start": a
/// call's sheet opens at the start of its detail, and stepping to another
/// call opens that one at its start, wherever the first was scrolled to.
#[test]
fn a_calls_sheet_opens_at_its_start() {
    use crate::agent::transcript::{ToolKind, ToolStatus};
    let mut f = Fixture::new();
    let call = |id: &str| call_with(id, "cargo test", ToolKind::Execute, ToolStatus::Completed, vec![cargo_output(&lines_of(200))]);
    f.feed(&[ready(), added(1, user("go")), added(2, call("c1")), added(3, crate::agent::test_support::agent("ok")), added(4, call("c2"))]);
    f.cx.dispatch_action(crate::actions::AgentPreviousToolCall);
    f.settle();
    assert_eq!(zone_sheet(&mut f), ZoneSheet::Tool { entry: EntryId(4) });
    assert!(sheet_at_start(&mut f), "a long detail opens at its start");
    assert_eq!(f.view.read_with(f.cx, |view, cx| view.sheet_scroller.read(cx).follow()), brindle_ui::Follow::Away);
    f.view.update(f.cx, |view, cx| view.sheet_scroller.update(cx, |scroller, cx| scroller.scroll_to_end(cx)));
    f.settle();
    assert!(!sheet_at_start(&mut f));
    f.cx.dispatch_action(crate::actions::AgentPreviousToolCall);
    f.settle();
    assert_eq!(zone_sheet(&mut f), ZoneSheet::Tool { entry: EntryId(2) });
    assert!(sheet_at_start(&mut f), "the next call opens at its start");
}

// ---- presses by name (`debug-pointer-hook`, task 5.1) ----
//
// Each presses where the frame recorded the name a pointer step gives
// (`--click @NAME`), through the fixture's `press`: the manual checks'
// presses, in a test window.

/// `@permission:N:allow-once` answers the permission with that option, and
/// on another, `@permission:N:reject-once` (its `Reject`) with that.
#[test]
fn a_press_on_a_permissions_buttons_answers_it() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("hi")), working(), added(2, permission())]);
    f.rest();
    f.press("permission:2:allow-once");
    assert_eq!(f.calls(), [Call::Answer(2, Some("allow-once".into()))]);
    f.feed(&[
        Event::Answered { id: EntryId(2), outcome: PermissionOutcome::Selected { option: "allow-once".into() } },
        added(3, permission()),
    ]);
    assert_eq!(f.hit("permission:2:reject-once"), Err(crate::pointer_hook::Miss::Absent), "an answered permission's buttons");
    f.rest();
    f.press("permission:3:reject-once");
    assert_eq!(f.calls(), [Call::Answer(3, Some("reject-once".into()))]);
}

/// `@stop` cancels the working turn; with the turn over, there is none to
/// press.
#[test]
fn a_press_on_stop_cancels_the_working_turn() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("hi")), working()]);
    f.press("stop");
    assert_eq!(f.calls(), [Call::Cancel]);
    f.feed(&[ended(StopReason::Cancelled)]);
    assert_eq!(f.hit("stop"), Err(crate::pointer_hook::Miss::Absent), "no turn, no stop button");
}

/// The queue row's buttons: `@queued:remove` takes a waiting text back;
/// once held with no turn, `@queued:send-again` sends it again and
/// `@queued:discard` drops it.
#[test]
fn presses_on_the_queue_rows_buttons_remove_send_again_and_discard() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("hi")), working(), slot(waiting())]);
    f.press("queued:remove");
    assert_eq!(f.calls(), [Call::Unqueue]);
    f.feed(&[ended(StopReason::Cancelled), slot(held())]);
    f.press("queued:send-again");
    assert_eq!(f.calls(), [Call::Resend]);
    f.press("queued:discard");
    assert_eq!(f.calls(), [Call::Unqueue], "discard asks the server to drop it");
}

/// `@thought:N` opens a thought, and a second press closes it.
#[test]
fn a_press_on_a_thoughts_trigger_opens_and_closes_it() {
    let mut f = Fixture::new();
    f.feed(&[
        ready(),
        added(1, user("hi")),
        added(2, Entry::Thought { text: "hmm".into() }),
        added(3, crate::agent::test_support::agent("Hello!")),
        ended(StopReason::EndTurn),
    ]);
    let open = |f: &mut Fixture| {
        f.zone.agent.read_with(f.cx, |agent, _| {
            agent.model().blocks().iter().any(|b| matches!(b.body, BlockBody::Thought { open: true, .. }))
        })
    };
    assert!(!open(&mut f));
    f.press("thought:2");
    assert!(open(&mut f), "the press opened it");
    f.press("thought:2");
    assert!(!open(&mut f), "the second closed it");
}

/// A message's copy button is in its footer with the pointer elsewhere
/// (`Message`'s "Actions in the footer", which replaced the hover-only
/// button), and still after a `--hover @entry:N`; its press puts the
/// message's Markdown source on the clipboard, and focus stays in the
/// prompt.
#[test]
fn a_press_on_a_messages_copy_button_copies_its_source() {
    let answer = "First:\n\n```sh\necho one\n```\n";
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("hi")), added(2, crate::agent::test_support::agent(answer)), ended(StopReason::EndTurn)]);
    assert!(f.hit("copy-message:2").is_ok(), "the button with the pointer elsewhere");
    f.hover("entry:2");
    assert!(f.hit("copy-message:2").is_ok(), "the button with the pointer over its entry");
    f.cx.write_to_clipboard(ClipboardItem::new_string("before".into()));
    f.press("copy-message:2");
    assert_eq!(f.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(answer), "the source");
    assert_eq!(f.focused(), Some(f.prompt_handle()), "focus stayed in the prompt");
}

/// `@continue` on an exited agent that can continue sends the restart,
/// and focus is on the prompt.
#[test]
fn a_press_on_continue_restarts_the_agent_with_focus_on_the_prompt() {
    let mut f = ended_view(Continuation::Resume, Some(FAKE_PROFILE));
    f.press("continue");
    assert!(matches!(f.calls().as_slice(), [Call::Restart(_)]), "the restart");
    assert_eq!(action(&mut f), None, "starting, nothing to continue");
    assert_eq!(f.focused(), Some(f.prompt_handle()), "focus on the prompt");
}

/// The choosing screen's buttons: `@conversations` asks for the
/// conversations palette, and `@new` chooses a new conversation.
#[test]
fn presses_on_the_choosing_screens_buttons_list_or_start_a_conversation() {
    let mut f = Fixture::new();
    let asked = std::rc::Rc::new(std::cell::Cell::new(0));
    let (agent, seen) = (f.zone.agent.clone(), asked.clone());
    let _asks = f.cx.update(|_, cx| {
        cx.subscribe(&agent, move |_, ask: &crate::agent::AgentAsk, _| {
            if matches!(ask, crate::agent::AgentAsk::Conversations) {
                seen.set(seen.get() + 1);
            }
        })
    });
    f.feed(&[Event::Agent { state: AgentState::Choosing { message: None } }]);
    f.press("conversations");
    assert_eq!(asked.get(), 1, "Conversations… opens the conversations palette");
    assert!(f.calls().is_empty());
    f.press("new");
    assert_eq!(f.calls(), [Call::Choose(None, Vec::new())], "New conversation");
}

/// A stopped zone's reason line by presses: `@conversations` asks for the
/// conversations palette, and `@new` starts a new conversation in the
/// zone, closing the old session and forgetting its conversation.
#[test]
fn presses_on_a_stopped_zones_buttons_list_or_start_a_conversation() {
    let mut f = ended_view(Continuation::Resume, Some(FAKE_PROFILE));
    let asked = std::rc::Rc::new(std::cell::Cell::new(0));
    let (agent, seen) = (f.zone.agent.clone(), asked.clone());
    let _asks = f.cx.update(|_, cx| {
        cx.subscribe(&agent, move |_, ask: &crate::agent::AgentAsk, _| {
            if matches!(ask, crate::agent::AgentAsk::Conversations) {
                seen.set(seen.get() + 1);
            }
        })
    });
    f.press("conversations");
    assert_eq!(asked.get(), 1, "Conversations… opens the conversations palette");
    assert!(f.calls().is_empty());
    f.press("new");
    assert_eq!(f.calls(), [Call::Close], "the old session closed for the new one");
    let forgotten = f.zone.agent.read_with(f.cx, |agent, _| agent.model().conversation().is_none());
    assert!(forgotten, "the old conversation is the zone's still");
}

/// The login row by presses (the keys' `the_login_questionnaire_…`): a
/// withheld method's row chooses nothing, a usable one's chooses it and
/// makes `Log in` pressable, `@login:submit` logs in with it, and while
/// that runs `@login:cancel` cancels it.
#[test]
fn presses_on_the_login_row_choose_log_in_and_cancel() {
    use crate::agent::transcript::{LoginKind, LoginMethod};
    let config = "[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"cmd\"\nargs = [\"/c\", \"fake-acp\", \"--acp\"]\n";
    let mut f = Fixture::of_profile(config, "Fake");
    let withheld = LoginMethod {
        id: "cli-login".into(),
        name: "Log in from the terminal".into(),
        description: None,
        kind: LoginKind::Terminal { args: vec!["login".into()], env: Default::default() },
    };
    let mut methods = login_methods();
    methods.push(withheld);
    f.feed(&[Event::Agent { state: AgentState::LoginRequired { message: "log in".into(), methods } }]);
    let choice = |f: &mut Fixture| f.view.read_with(f.cx, |view, _| view.login_choice().map(|id| id.to_string()));
    f.press("login:cli-login");
    assert_eq!(choice(&mut f), None, "a withheld method is never chosen");
    f.press("login:submit");
    assert!(f.calls().is_empty(), "Log in with nothing chosen");
    f.press("login:api-key");
    assert_eq!(choice(&mut f).as_deref(), Some("api-key"));
    f.press("login:submit");
    assert_eq!(f.calls(), [Call::Login("api-key".into())]);
    f.zone.sink.reply(1, Ok(()));
    f.feed(&[Event::Agent { state: AgentState::LoggingIn { method: "api-key".into(), name: "API Key".into() } }]);
    f.press("login:cancel");
    assert_eq!(f.calls(), [Call::Cancel]);
}

/// A press on an `@` word's file row (the prompt input's suggestion rows
/// have no name of their own, so it presses the row where the frame drew
/// it) attaches the file as a link and writes its path out, and the prompt
/// keeps focus.
#[test]
fn a_press_on_a_mentions_file_row_attaches_it_and_keeps_the_prompt_focused() {
    use crate::agent::model::Draft;
    use crate::server::agent::FoundFiles;
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    f.cx.simulate_input("fix @ma");
    f.settle();
    // The `@` searched at once, and the word typed after it waits for
    // that answer.
    assert_eq!(f.calls(), [Call::FindFiles("".into())]);
    let found = |query: &str| FoundFiles {
        query: query.into(),
        paths: vec!["src/main.rs".into(), "docs/main.md".into()],
        partial: false,
    };
    f.zone.sink.files(1, found(""));
    f.settle();
    assert_eq!(f.calls(), [Call::FindFiles("ma".into())]);
    f.zone.sink.files(2, found("ma"));
    f.settle();
    let row = f.cx.debug_bounds("prompt-suggestion-1").expect("the second file's row");
    f.cx.simulate_mouse_move(row.center(), None, Modifiers::none());
    f.cx.simulate_click(row.center(), Modifiers::none());
    f.settle();
    f.zone.agent.read_with(f.cx, |agent, _| assert_eq!(agent.model().drafts(), [Draft::link("docs/main.md")]));
    assert_eq!(f.draft(), "fix @docs/main.md ", "the word written out");
    assert_eq!(f.focused(), Some(f.prompt_handle()), "the prompt kept focus");
}

// OpenSpec change `ui-accessibility`, task 3.6: the zone's tree.

mod a11y {
    use brindle_ui::a11y::Role;

    use super::*;
    use crate::test_support::a11y::{self as tree, A11yTree, Node};

    impl Fixture {
        /// The window's tree, active from now on.
        fn tree(&mut self) -> A11yTree {
            tree::activate(self.cx);
            A11yTree::read(self.cx)
        }
    }

    /// A message node's spoken text: its synthetic label's value.
    fn spoken<'a>(tree: &'a A11yTree, message: &Node) -> Option<&'a str> {
        tree.children_of(message).into_iter().find(|child| child.synthetic).and_then(|label| label.value.as_deref())
    }

    /// The conversation's messages, in order: (author, text).
    fn messages(tree: &A11yTree) -> Vec<(String, String)> {
        let log = tree.find(Role::Log, CONVERSATION);
        tree.descendants_of(log)
            .into_iter()
            .filter(|node| node.is(Role::Article))
            .map(|node| (node.name().to_string(), spoken(tree, node).unwrap_or_default().to_string()))
            .collect()
    }

    /// `A reply arrives`: the log holds `You` with `Fix it`, then the
    /// agent's name with `Done.`.
    #[test]
    fn a_prompt_and_its_reply_read_in_order() {
        let mut f = Fixture::new();
        f.feed(&[ready(), added(1, user("Fix it")), added(2, crate::agent::test_support::agent("Done."))]);
        let tree = f.tree();
        assert_eq!(
            messages(&tree),
            [("You".to_string(), "Fix it".to_string()), ("Fake Agent".to_string(), "Done.".to_string())],
            "{}",
            tree.outline()
        );
    }

    /// The text is built only while the tree is active.
    #[test]
    fn a_messages_text_is_spoken_only_while_the_tree_is_active() {
        assert_eq!(message_speech(MessageFrom::User, "Agent", true, true, Some("hi")), ("You".into(), Some("hi".into())));
        assert_eq!(message_speech(MessageFrom::Assistant, "Agent", true, false, Some("hi")), ("Agent".into(), None));
        assert_eq!(message_speech(MessageFrom::Assistant, "Agent", false, true, Some("hi")).1, None, "a later part");
    }

    /// `A permission is pending`: an alert naming the request, holding its
    /// buttons named by their labels.
    #[test]
    fn a_pending_permission_is_an_alert_with_named_buttons() {
        let mut f = Fixture::new();
        f.feed(&[ready(), added(1, user("go")), added(2, permission())]);
        let tree = f.tree();
        let alert = tree.find(Role::Alert, "Run cargo test?");
        let buttons: Vec<&str> =
            tree.descendants_of(alert).into_iter().filter(|node| node.is(Role::Button)).map(|node| node.name()).collect();
        assert_eq!(buttons, ["Reject", "Allow once"], "{}", tree.outline());
        assert_eq!(spoken(&tree, alert), Some("The call's details aren't held here"));
    }

    /// `A command the title doesn't hold` (OpenSpec change
    /// `agents-permission-command`): the alert, named by the agent's title,
    /// holds the command and its directory as text.
    #[test]
    fn a_pending_permission_reads_its_command() {
        use crate::agent::transcript::{Ask, Asked, AskedCommand, AskedDir, AskedRun, ThreadId, ToolKind, ToolStatus};
        let Entry::Permission { description, options, outcome, .. } = permission() else { unreachable!() };
        let cwd = AskedDir { path: "/srv/app".into(), session: false };
        let command = AskedCommand { text: "npm publish".into(), cwd: Some(cwd), cut: false };
        let asks = Some(Asked { by_hand: None, run: Some(AskedRun::Command(command)), input: None });
        let ask = Entry::Permission { call: None, title: "Run command?".into(), description, asks, options, outcome };
        let mut f = Fixture::new();
        f.feed(&[ready(), added(1, user("go")), added(2, ask)]);
        let tree = f.tree();
        let alert = tree.find(Role::Alert, "Run command?");
        assert_eq!(spoken(&tree, alert), Some("In /srv/app\nFrom the request:\nnpm publish"), "{}", tree.outline());

        // A subagent's, in the main conversation.
        let Entry::Permission { call, description, options, outcome, .. } = permission() else { unreachable!() };
        let cwd = AskedDir { path: "/srv/app".into(), session: false };
        let command = AskedCommand { text: "npm publish".into(), cwd: Some(cwd), cut: false };
        let asks = Some(Asked { by_hand: None, run: Some(AskedRun::Command(command)), input: None });
        let request = Entry::Permission { call, title: "Run command?".into(), description, asks, options, outcome };
        let held = Some(Entry::tool("c1".into(), "Terminal".into(), ToolKind::Execute, ToolStatus::Pending));
        let mut f = Fixture::new();
        f.feed(&[ready(), added(1, user("go")), Event::Asked(Box::new(Ask { thread: ThreadId(1), entry: EntryId(3), request, call: held }))]);
        let tree = f.tree();
        let alert = tree.find(Role::Alert, "Subagent asks: Run command?");
        assert_eq!(spoken(&tree, alert), Some("In /srv/app\nFrom the request:\nnpm publish"), "{}", tree.outline());
    }

    /// `Focus in the prompt`: the focused node is a multi-line input named
    /// `Prompt` with the input's placeholder.
    #[test]
    fn the_focused_prompt_is_a_named_multiline_input() {
        let mut f = Fixture::new();
        f.feed(&[ready()]);
        f.focus_prompt();
        let tree = f.tree();
        let focused = tree.focused().unwrap_or_else(|| panic!("a focused node: {}", tree.outline()));
        assert!(focused.is(Role::MultilineTextInput), "{}", tree.outline());
        assert_eq!((focused.name(), focused.placeholder.as_deref()), ("Prompt", Some("Message the agent")));
    }

    /// Earlier messages loaded above keep the existing rows' node ids: a
    /// message's node is keyed by its entry, not its row.
    #[test]
    fn earlier_messages_keep_the_rows_node_ids() {
        use crate::agent::transcript::{PAGE_BYTES, Transcript};
        let mut f = Fixture::new();
        let mut server = Transcript::new();
        let mut events = vec![ready(), added(1, user("go"))];
        for n in 0..40 {
            events.push(added(n + 2, Entry::agent(format!("{n} {}", "x".repeat(20 * 1024)))));
        }
        events.push(ended(StopReason::EndTurn));
        for event in &events {
            server.apply(event).unwrap();
        }
        f.zone.sink.replay(true);
        f.zone.sink.transcript(server.page(PAGE_BYTES).iter().map(Event::to_value).collect()).unwrap();
        f.zone.sink.replay(false);
        f.settle();
        let window = f.zone.shared.lock().transcript().window().expect("800 KiB is paged");
        let last = |tree: &A11yTree| {
            tree.with_role(Role::Article)
                .into_iter()
                .find(|node| node.element_id.as_deref().is_some_and(|id| id.contains("agent-message-41-0")))
                .map(|node| node.id.clone())
                .unwrap_or_else(|| panic!("the last message's node: {}", tree.outline()))
        };
        let before = last(&f.tree());

        let blocks = |f: &mut Fixture| f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().blocks().len());
        let shown = blocks(&mut f);
        f.view.update(f.cx, |view, cx| view.agent.update(cx, |agent, cx| agent.fetch_if_due(true, false, cx)));
        f.settle();
        let request = f.zone.last_request();
        let fetched = server.fetch(window.from, PAGE_BYTES);
        f.zone.sink.page(request, fetched.events.iter().map(Event::to_value).collect(), Some(fetched.more)).unwrap();
        f.zone.sink.reply(request, Ok(()));
        f.settle();
        assert!(blocks(&mut f) > shown, "the page went in front");
        f.view.update(f.cx, |view, cx| view.scroller.update(cx, |scroller, cx| scroller.scroll_to_end(cx)));
        assert_eq!(last(&A11yTree::read(f.cx)), before, "the last message kept its node");
    }
}

// `agents-air-session-management` 6.2: Rewind and Fork in a user
// message's footer.

/// User entry `id` saying `text`, with a point the agent's cursor allows
/// `uses` at.
fn pointed(id: u64, text: &str, uses: crate::agent::transcript::PointUse) -> Event {
    let point = crate::agent::transcript::Point { cursor: format!("c{id}"), uses };
    added(id, Entry::User { text: text.into(), attachments: Vec::new(), point: Some(point), steered: false })
}

/// The conversation, which forks.
fn forking() -> Event {
    let conversation = Conversation {
        id: "sess-1".into(),
        cwd: "/home/u/src".into(),
        continuation: Continuation::Resume,
        title: None,
        usage: None,
        retitle: false,
        fork: true,
        details: Default::default(),
    };
    Event::Conversation { conversation }
}

/// Whether user entry `n` shows Rewind and Fork in a frame drawn now.
fn actions_shown(f: &mut Fixture, n: u64) -> (bool, bool) {
    (f.hit(&format!("rewind:{n}")).is_ok(), f.hit(&format!("fork:{n}")).is_ok())
}

/// Decision 10: a pointed user message shows Rewind and Fork in its
/// footer while the agent is ready, its core manages and no turn runs; a
/// turn hides both (rather than drawing them disabled), a waiting prompt
/// hides Rewind alone, and a core without `manage` shows neither. A
/// message without a point never shows them.
#[test]
fn a_user_messages_rewind_and_fork_show_only_while_they_can_run() {
    use crate::agent::transcript::PointUse;
    let mut f = Fixture::new();
    f.zone.manages.set(true);
    f.feed(&[
        ready(),
        forking(),
        pointed(1, "hi", PointUse::ForkAndRewind),
        added(2, crate::agent::test_support::agent("Hello!")),
        added(3, user("no point")),
        ended(StopReason::EndTurn),
    ]);
    assert_eq!(actions_shown(&mut f, 1), (true, true), "idle: both");
    assert_eq!(actions_shown(&mut f, 3), (false, false), "no point, no actions");

    f.feed(&[working()]);
    assert_eq!(actions_shown(&mut f, 1), (false, false), "a turn runs: neither");
    f.feed(&[ended(StopReason::EndTurn), slot(waiting())]);
    assert_eq!(actions_shown(&mut f, 1), (false, true), "a waiting prompt: Fork alone");
    f.feed(&[slot(Slot::Empty)]);
    assert_eq!(actions_shown(&mut f, 1), (true, true), "the slot empty again");

    f.zone.manages.set(false);
    f.feed(&[ended(StopReason::EndTurn)]);
    assert_eq!(actions_shown(&mut f, 1), (false, false), "a core without manage");
}

/// The actions aren't keyboard stops (G9): tab from the prompt never
/// reaches them, though they are drawn.
#[test]
fn the_message_actions_are_not_keyboard_stops() {
    use crate::agent::transcript::PointUse;
    let mut f = Fixture::new();
    f.zone.manages.set(true);
    f.feed(&[ready(), forking(), pointed(1, "hi", PointUse::ForkAndRewind), ended(StopReason::EndTurn)]);
    let before = f.tabs(8);
    f.zone.manages.set(false);
    f.feed(&[ended(StopReason::EndTurn)]);
    assert_eq!(actions_shown(&mut f, 1), (false, false));
    f.focus_prompt();
    assert_eq!(f.tabs(8), before, "the same stops with the actions drawn as without");
}

/// A press on Fork sends `AGENT_FORK` before that message at once, and
/// the fork out hides the actions; a press on Rewind sends nothing, but
/// asks the window for its confirmation.
#[test]
fn a_press_on_fork_forks_at_once_and_rewind_asks_first() {
    use std::cell::RefCell;
    use crate::agent::transcript::PointUse;
    let mut f = Fixture::new();
    f.zone.manages.set(true);
    f.feed(&[ready(), forking(), pointed(1, "hi", PointUse::ForkAndRewind), ended(StopReason::EndTurn)]);
    let asked = Rc::new(RefCell::new(Vec::new()));
    let seen = asked.clone();
    let agent = f.zone.agent.clone();
    let _ask = f.cx.update(|_, cx| {
        cx.subscribe(&agent, move |_, ask: &crate::agent::AgentAsk, _| seen.borrow_mut().push(ask.clone()))
    });
    f.press("rewind:1");
    assert!(f.calls().is_empty(), "nothing sent before the confirmation");
    assert_eq!(*asked.borrow(), [crate::agent::AgentAsk::ConfirmRewind { entry: EntryId(1) }]);
    f.press("fork:1");
    assert_eq!(f.calls(), [Call::Fork(Some(1))]);
    assert_eq!(actions_shown(&mut f, 1), (false, false), "the fork out hides the actions");
}

/// OpenSpec change `agents-permission-looks`: a long option wraps in its
/// button, which stays inside the zone, whole for Codex's 198 characters;
/// one of 4,096 characters is cut at a few lines, so the options after it
/// stay in reach; short ones sit side by side as before. In the conversation
/// that asked, and in a subagent's request in the main one.
#[test]
fn long_options_wrap_and_every_option_stays_in_reach() {
    use crate::agent::transcript::{Ask, ThreadId};
    for in_main in [false, true] {
        for width in [700., 460., 320.] {
            let mut f = Fixture::new();
            f.cx.simulate_resize(gpui::size(px(width), px(900.)));
            f.feed(&[ready(), added(1, user("go"))]);
            f.feed(&match in_main {
                true => vec![Event::Asked(Box::new(Ask { thread: ThreadId(1), entry: EntryId(3), request: permission_with_long_options(), call: None }))],
                false => vec![working(), added(2, permission_with_long_options())],
            });
            f.settle();
            let case = format!("{width}px wide, in main: {in_main}");
            let zone = bounds_of(&mut f, "message-scroller");
            let buttons: Vec<_> = ["confirmation-button-0", "confirmation-button-1", "confirmation-button-2", "confirmation-button-3"]
                .iter()
                .map(|name| bounds_of(&mut f, name))
                .collect();
            for (ix, button) in buttons.iter().enumerate() {
                assert!(button.left() >= zone.left() && button.right() <= zone.right(), "{case}: option {ix} at {button:?} in {zone:?}");
                assert!(button.top() >= px(0.) && button.bottom() <= px(900.), "{case}: option {ix} out of view at {button:?}");
            }
            let line = buttons[0].size.height;
            assert!(buttons[1].size.height > line, "{case}: Codex's option wraps: {:?}", buttons[1].size.height);
            // Whole in a window of ordinary width; in a very narrow one it is
            // cut too, and the rest is in its tooltip and its name.
            assert!(width < 460. || buttons[1].size.height < buttons[2].size.height, "{case}: Codex's is whole, the hostile one is cut: {buttons:?}");
            assert!(buttons[2].size.height <= line * 6., "{case}: the hostile one is bounded at six lines: {:?}", buttons[2].size.height);
            // Under each other, the short ones first side by side.
            assert!(buttons[0].right() < buttons[1].left() || buttons[1].top() >= buttons[0].bottom(), "{case}");
            assert!(buttons[3].top() >= buttons[2].bottom(), "{case}: the last option under the hostile one");
        }
    }
}

/// How many lines `text` takes in `width` as a request's option button
/// draws it: the chrome's font, medium, at a small button's size.
fn lines_in(f: &mut Fixture, text: &str, width: gpui::Pixels, rem: gpui::Pixels) -> usize {
    use brindle_ui::{ActiveFont as _, ActiveTheme as _};
    f.cx.update(|window, cx| {
        let style = brindle_ui::button_style(ButtonVariant::Destructive, ButtonSize::Sm, &cx.ui_theme());
        let size = style.text_size.to_pixels(rem);
        let font = gpui::Font { weight: gpui::FontWeight::MEDIUM, ..gpui::font(cx.ui_font()) };
        let run = gpui::TextRun { len: text.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
        let shaped = window.text_system().shape_text(text.to_string().into(), size, &[run], Some(width), None);
        shaped.map(|lines| lines.iter().map(|line| line.wrap_boundaries().len() + 1).sum()).unwrap_or(0)
    })
}

/// OpenSpec change `agents-permission-looks`, the property of an option's
/// text: all of it is on its button, or the row says it whole above the
/// command, in the agent's words (above the call's detail). Whether a button
/// cut it is what it drew, in the font in use: a text of under 100
/// characters on seven lines, one of 5,000 with hidden and blank characters,
/// Codex's, in a wide zone and in narrow ones, in the conversation that
/// asked and for a subagent's request in the main one.
#[test]
fn an_option_cut_on_its_button_is_whole_above_the_command() {
    use crate::agent::transcript::{Ask, Asked, AskedCommand, AskedRun, ThreadId};
    let seven = "Allow once\nand the second line\nthe third\nfourth\nfifth\nsixth\nseventh";
    let hostile = format!("Yes\u{202e}{}no\r\n{}", " ".repeat(600), "word ".repeat(1000));
    let names = ["No", seven, hostile.as_str(), CODEX_OPTION, "Yes, proceed"];
    let kinds = [PermissionKind::RejectOnce, PermissionKind::AllowOnce, PermissionKind::AllowAlways, PermissionKind::AllowAlways, PermissionKind::AllowOnce];
    let buttons = ["confirmation-button-0", "confirmation-button-1", "confirmation-button-2", "confirmation-button-3", "confirmation-button-4"];
    let lines = [
        "confirmation-option-in-full-0",
        "confirmation-option-in-full-1",
        "confirmation-option-in-full-2",
        "confirmation-option-in-full-3",
        "confirmation-option-in-full-4",
    ];
    for in_main in [false, true] {
        for width in [700., 320., 220.] {
            let options: Vec<PermissionOption> =
                names.iter().zip(kinds).enumerate().map(|(ix, (name, kind))| PermissionOption { id: format!("o{ix}"), name: (*name).into(), kind, cut: false }).collect();
            let Entry::Permission { call: named, outcome, .. } = permission() else { unreachable!() };
            let run = Some(AskedRun::Command(AskedCommand { text: "rm -rf x".into(), cwd: None, cut: false }));
            let ask = Entry::Permission {
                call: named,
                title: "Run command?".into(),
                description: None,
                asks: Some(Asked { by_hand: None, run, input: Some(r#"{"command": "rm -rf x"}"#.into()) }),
                options,
                outcome,
            };
            let mut f = Fixture::new();
            f.cx.simulate_resize(gpui::size(px(width), px(4000.)));
            f.feed(&[ready(), added(1, user("go"))]);
            f.feed(&match in_main {
                true => vec![Event::Asked(Box::new(Ask { thread: ThreadId(1), entry: EntryId(3), request: ask, call: None }))],
                false => vec![working(), added(2, ask)],
            });
            f.settle();
            f.settle();
            let detail = if in_main { "agent-ask-detail" } else { "agent-permission-detail" };
            let case = format!("{width}px wide, in main: {in_main}");
            let mut cut_ones = 0;
            for (ix, name) in names.iter().enumerate() {
                let button = bounds_of(&mut f, buttons[ix]);
                let label = asked::option_label(name);
                // The button's text has its width less its paddings and
                // border.
                // The conversation's rem is its own: a small button is 2rem.
                let rem = bounds_of(&mut f, buttons[0]).size.height / 2.;
                let inner = f.cx.update(|_, cx| {
                    use brindle_ui::ActiveTheme as _;
                    let style = brindle_ui::button_style(permission_variant(kinds[ix]), ButtonSize::Sm, &cx.ui_theme());
                    let border = if style.border.is_some() { px(2.) } else { px(0.) };
                    button.size.width - style.padding_x.to_pixels(rem) * 2. - border
                });
                // The width is known to a pixel or two: a text that needs
                // more than the lines at the wider guess is cut, and one
                // that doesn't at the narrower is whole; between them it
                // may be either, as a word falls.
                let (wide, narrow) = (lines_in(&mut f, &label, inner + px(2.), rem), lines_in(&mut f, &label, inner - px(2.), rem));
                let line = f.cx.debug_bounds(lines[ix]);
                assert!(wide <= brindle_ui::ACTION_LINES || line.is_some(), "{case}: option {ix} is cut ({wide} lines) and not said whole");
                assert!(narrow > brindle_ui::ACTION_LINES || line.is_none(), "{case}: option {ix} is whole ({narrow} lines) yet said");
                if let Some(line) = line {
                    cut_ones += 1;
                    let detail = bounds_of(&mut f, detail);
                    assert!(line.bottom() <= detail.top(), "{case}: option {ix}'s line {line:?} is above the detail {detail:?}");
                    assert!(line.bottom() <= button.top(), "{case}: and above the buttons");
                }
            }
            // The 5,000 characters are cut in any zone; the seven short
            // lines, in none of these.
            assert!(cut_ones >= 1, "{case}");
            assert!(f.cx.debug_bounds(lines[2]).is_some(), "{case}: 5,000 characters are cut");
            assert!(width < 300. || f.cx.debug_bounds(lines[1]).is_none(), "{case}: seven short lines are whole");
            assert!(f.cx.debug_bounds(lines[0]).is_none() && f.cx.debug_bounds(lines[4]).is_none(), "{case}: short ones are whole");
            // Codex's shows whole in a zone of ordinary width.
            assert!(width < 460. || f.cx.debug_bounds(lines[3]).is_none(), "{case}: Codex's is whole");
            assert!(width > 250. || f.cx.debug_bounds(lines[3]).is_some(), "{case}: Codex's is cut in a narrow zone");
        }
    }
}

/// OpenSpec change `agents-permission-looks`: an option whose name the
/// server cut at its bound is said above its request even where its button
/// shows all that is kept, and the words don't claim that it is whole.
#[test]
fn an_option_the_server_cut_is_said_so_above_the_request() {
    let option = |id: &str, name: &str, kind, cut| PermissionOption { id: id.into(), name: name.into(), kind, cut };
    let Entry::Permission { call, title, description, asks, outcome, .. } = permission() else { unreachable!() };
    let options = vec![
        option("no", "No", PermissionKind::RejectOnce, false),
        option("always", "Yes, and always", PermissionKind::AllowAlways, true),
        option("once", "Yes", PermissionKind::AllowOnce, false),
    ];
    let mut f = Fixture::new();
    f.cx.simulate_resize(gpui::size(px(700.), px(900.)));
    f.feed(&[ready(), added(1, user("go")), working(), added(2, Entry::Permission { call, title, description, asks, options, outcome })]);
    f.settle();
    f.settle();
    assert!(f.cx.debug_bounds("confirmation-option-in-full-0").is_none());
    let said = bounds_of(&mut f, "confirmation-option-in-full-1");
    assert!(f.cx.debug_bounds("confirmation-option-in-full-2").is_none());
    assert!(said.bottom() <= bounds_of(&mut f, "confirmation-button-1").top(), "above the buttons");
}
