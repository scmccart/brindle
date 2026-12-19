//! A question's card, its summary row, the prompt input while it waits,
//! and the agent's own turn, in a GPUI test window (OpenSpec change
//! `agents-form-elicitation`, tasks 5.2 to 5.7).

use std::collections::BTreeMap;

use brindle_remote_protocol::client::Reply;
use brindle_ui::TextInput;
use serde_json::json;

use super::*;
use crate::agent::model::{FieldDraft, Placement, QUEUED_UNTIL_ANSWERED, SingleChoice};
use crate::agent::transcript::{
    AgentTurn, Choice, Field, FieldKind, Form, FormValue, OtherAnswer, QuestionOutcome, TextFormat, ToolKind, ToolStatus,
};
use crate::pointer_hook::QuestionPart;

fn field(key: &str, title: &str, required: bool, kind: FieldKind) -> Field {
    Field { key: key.into(), title: Some(title.into()), description: None, required, secret: false, kind }
}

fn choice(value: &str, title: &str) -> Choice {
    Choice { value: value.into(), title: title.into(), description: None, preview: Some(format!("{title} preview")) }
}

fn other(key: &str) -> Option<OtherAnswer> {
    Some(OtherAnswer { key: key.into(), title: "Other".into(), description: None })
}

fn text(max: Option<u32>, format: Option<TextFormat>) -> FieldKind {
    FieldKind::Text { format, min_length: None, max_length: max, pattern: None, default: None }
}

/// A required text field `name` of at most 8 characters.
fn name() -> Field {
    field("name", "Name", true, text(Some(8), None))
}

/// A required single-select `db`, `Postgres` or `SQLite`, each with a
/// preview, and an `Other` answer under `db_custom`.
fn db() -> Field {
    field(
        "db",
        "Database",
        true,
        FieldKind::Single { choices: vec![choice("pg", "Postgres"), choice("sqlite", "SQLite")], default: None, other: other("db_custom") },
    )
}

/// An optional multi-select `targets`, `Linux` or `Windows`, and an `Other`
/// answer under `targets_other`.
fn targets() -> Field {
    field(
        "targets",
        "Targets",
        false,
        FieldKind::Multi {
            choices: vec![choice("linux", "Linux"), choice("windows", "Windows")],
            min_items: None,
            max_items: None,
            default: Vec::new(),
            other: other("targets_other"),
        },
    )
}

/// A waiting question naming tool call `call`, asking `fields`.
fn ask(call: Option<&str>, fields: Vec<Field>) -> Entry {
    Entry::Question {
        call: call.map(Into::into),
        message: "Which database?".into(),
        form: Form { title: None, description: None, fields },
        outcome: None,
    }
}

/// The agent's message before its question, entry 2 (ids run on).
fn said() -> Event {
    added(2, crate::agent::test_support::agent("Let me ask."))
}

fn replied(id: u64, outcome: QuestionOutcome) -> Event {
    Event::Replied { id: EntryId(id), outcome }
}

impl Fixture {
    /// A fixture whose window is the focused one, as the user's is: GPUI's
    /// test window starts inactive, and an inactive window tells no focus
    /// listener (the card's fields learn they were left from those).
    fn active() -> Self {
        let mut f = Self::new();
        activate(f.cx);
        f.focus_prompt();
        f
    }

    /// The zone's stop with keyboard focus, as the focus line words it.
    fn stop(&mut self) -> Option<String> {
        let view = self.view.clone();
        self.cx.update(|window, cx| view.read(cx).focused_stop(window, cx))
    }

    fn question_handle(&mut self, entry: u64, part: QuestionPart) -> Option<FocusHandle> {
        self.view.read_with(self.cx, |view, cx| view.question_handle(EntryId(entry), &part, cx))
    }

    fn question_block(&mut self, entry: u64) -> Option<usize> {
        self.view.read_with(self.cx, |view, cx| view.agent.read(cx).model().question_block(EntryId(entry)))
    }

    /// Focuses text input `input` of a card and types `text` into it.
    fn type_into(&mut self, input: &Entity<TextInput>, text: &str) {
        let handle = input.read_with(self.cx, |input, cx| input.focus_handle(cx));
        self.focus(&handle);
        self.cx.simulate_input(text);
        self.settle();
    }

    fn inputs(&mut self, entry: u64, key: &str) -> (Option<Entity<TextInput>>, Option<Entity<TextInput>>) {
        self.view.read_with(self.cx, |view, _| view.question_inputs(EntryId(entry), key))
    }

    fn draft_of(&mut self, entry: u64, key: &str) -> Option<FieldDraft> {
        self.view.read_with(self.cx, |view, cx| {
            view.agent.read(cx).model().question_draft(EntryId(entry)).and_then(|draft| draft.fields.get(key).cloned())
        })
    }

    fn placeholder(&mut self) -> String {
        self.view.read_with(self.cx, |view, cx| view.prompt.read(cx).area().read(cx).placeholder().to_string())
    }

    fn block_texts(&mut self) -> Vec<(u64, BlockBody)> {
        self.view.read_with(self.cx, |view, cx| {
            view.agent.read(cx).model().blocks().iter().map(|block| (block.entry.0, block.body.clone())).collect()
        })
    }
}

/// Makes `cx`'s window the focused one.
fn activate(cx: &mut VisualTestContext) {
    cx.deactivate_window();
    cx.update(|window, _| window.activate_window());
    settle(cx);
    assert!(cx.update(|window, _| window.is_window_active()), "the window isn't active");
}

/// What a submit sent, by key.
fn sent(pairs: &[(&str, serde_json::Value)]) -> Call {
    let values: BTreeMap<String, serde_json::Value> = pairs.iter().map(|(key, value)| (key.to_string(), value.clone())).collect();
    Call::Reply(3, Reply::Submit { values })
}

/// The spec's "In its tool call's place" and "Naming no tool call": the
/// card stands where the call's line was, which isn't drawn, and a
/// question naming no call ends the conversation.
#[test]
fn the_card_stands_in_its_calls_place_or_ends_the_conversation() {
    let mut f = Fixture::active();
    let tool = Entry::tool("call_1".into(), "AskUserQuestion".into(), ToolKind::Other, ToolStatus::Pending);
    f.feed(&[ready(), added(1, user("hi")), working(), added(2, tool), added(3, ask(Some("call_1"), vec![name()]))]);
    let blocks = f.block_texts();
    assert!(blocks.iter().all(|(entry, _)| *entry != 2), "the call's line isn't drawn: {blocks:?}");
    assert!(f.question_block(3).is_some());
    assert!(f.cx.debug_bounds("agent-question 3").is_some(), "the card is drawn");
    f.feed(&[added(4, ask(None, vec![name()]))]);
    let last = f.block_texts().len() - 1;
    assert_eq!(f.question_block(4), Some(last), "at the end");
    assert!(f.cx.debug_bounds("agent-question 4").is_some());
}

/// The spec's "Into a question": the card's stops come after the
/// permissions' (none here), each field's control in order, the `Other`
/// input after its group, then `Skip`; `Submit` only once it is enabled.
#[test]
fn tab_walks_the_cards_controls_then_skip_and_submit() {
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, vec![name(), db()]))]);
    let mut stops = Vec::new();
    for _ in 0..4 {
        f.cx.simulate_keystrokes("tab");
        stops.push(f.stop().unwrap_or_default());
    }
    assert_eq!(stops, ["question:3:field:name", "question:3:option:db=pg", "question:3:other:db", "question:3:cancel"]);
    assert_eq!(f.question_handle(3, QuestionPart::Submit), None, "disabled until valid");
    // A pick shows the note box, a stop after the Other input.
    f.cx.simulate_keystrokes("shift-tab shift-tab");
    assert_eq!(f.stop().as_deref(), Some("question:3:option:db=pg"));
    f.cx.simulate_keystrokes("down");
    f.settle();
    assert_eq!(f.stop().as_deref(), Some("question:3:option:db=sqlite"), "the arrows choose");
    assert!(f.question_handle(3, QuestionPart::Note("db".into())).is_some());
    let (Some(name), _) = f.inputs(3, "name") else { panic!("a text field's input") };
    f.type_into(&name, "Ada");
    assert!(f.question_handle(3, QuestionPart::Submit).is_some(), "enabled once valid");
}

/// The spec's "Escape skips": escape in a card's field sends a skip, not a
/// stop of the turn.
#[test]
fn escape_in_the_card_skips_the_question() {
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, vec![name()]))]);
    let (Some(name), _) = f.inputs(3, "name") else { panic!("a text field's input") };
    f.type_into(&name, "Ada");
    f.calls();
    f.cx.simulate_keystrokes("escape");
    f.settle();
    assert_eq!(f.calls(), [Call::Reply(3, Reply::Skip)]);
}

/// The spec's "Out of bounds" and "Required and empty": `Submit` is
/// disabled while a field breaks its rules, the error shows once the field
/// is left, and enter in a text field submits once it can.
#[test]
fn submit_waits_for_valid_values_and_enter_submits() {
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, vec![name()]))]);
    assert!(f.cx.debug_bounds("field-error").is_none(), "no error before the field is left");
    let (Some(name), _) = f.inputs(3, "name") else { panic!("a text field's input") };
    f.type_into(&name, "Ada Lovelace");
    assert!(f.cx.debug_bounds("field-error").is_none(), "still in the field");
    f.calls();
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.calls(), [], "enter sends nothing while the field breaks its rules");
    f.cx.simulate_keystrokes("tab");
    f.settle();
    assert!(f.cx.debug_bounds("field-error").is_some(), "shown once left");
    assert_eq!(f.question_handle(3, QuestionPart::Submit), None);
    let handle = name.read_with(f.cx, |input, cx| input.focus_handle(cx));
    f.focus(&handle);
    f.cx.simulate_keystrokes("ctrl-a backspace");
    f.cx.simulate_input("Ada");
    f.settle();
    assert!(f.cx.debug_bounds("field-error").is_none(), "fixed");
    f.calls();
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.calls(), [sent(&[("name", json!("Ada"))])]);
}

/// The spec's "Tab to a question below the view" and "Scrolled away": tab
/// from the prompt reveals the card with its first field focused; scrolled
/// out of view, focus goes back to the prompt and the typed value stays.
#[test]
fn a_focused_question_control_is_revealed_and_given_back() {
    let mut f = Fixture::active();
    long_turn(&mut f);
    for _ in 0..3 {
        page_up(&mut f);
    }
    f.feed(&[added(22, ask(None, vec![name()]))]);
    let block = f.question_block(22).expect("waiting");
    assert_eq!(drawn(&mut f, block).0, None, "below the view");
    f.cx.simulate_keystrokes("tab");
    f.settle();
    assert_eq!(f.stop().as_deref(), Some("question:22:field:name"));
    let (bounds, viewport) = drawn(&mut f, block);
    let bounds = bounds.expect("revealed");
    assert!(bounds.top() >= viewport.top() - px(0.5) && bounds.top() < viewport.bottom(), "{bounds:?} in {viewport:?}");
    f.cx.simulate_input("Ada");
    f.settle();
    for _ in 0..3 {
        page_up(&mut f);
    }
    assert_eq!(drawn(&mut f, block).0, None, "out of view");
    let prompt = f.prompt_handle();
    assert_eq!(f.focused(), Some(prompt));
    assert_eq!(f.draft_of(22, "name"), Some(FieldDraft::Text("Ada".into())), "the value kept");
    assert!(!f.calls().iter().any(|call| matches!(call, Call::Reply(..))), "nothing answered");
}

/// Decision 11: a refused reply's reason shows beside the card's buttons,
/// not beside the prompt input, and goes when a press sends again.
#[test]
fn a_refused_reply_shows_its_reason_beside_the_cards_buttons() {
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, vec![db()]))]);
    assert!(f.cx.debug_bounds("field-error").is_none());
    let skip = f.question_handle(3, QuestionPart::Cancel).expect("Skip");
    f.focus(&skip);
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.calls(), [Call::Reply(3, Reply::Skip)]);
    let why = "session 8: question 3 can't be answered now";
    f.zone.sink.reply(1, Err(crate::server::agent::ReplyError::Failed(why.into())));
    f.settle();
    let error = f.cx.debug_bounds("field-error").expect("the reason is drawn");
    let card = f.cx.debug_bounds("agent-question 3").expect("the card");
    assert!(card.contains(&error.center()), "in the card: {error:?} in {card:?}");
    assert_eq!(f.reason(), None, "not beside the prompt input");
    f.view.read_with(f.cx, |view, cx| assert_eq!(view.agent.read(cx).model().question_refusal(EntryId(3)), Some(why)));
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert!(f.cx.debug_bounds("field-error").is_none(), "sent again");
}

/// The spec's "Answered", "Withdrawn" and "Turn stopped": an answered
/// question is a summary row, its call's line shown again; each ending's
/// words.
#[test]
fn an_answered_question_is_its_summary_row() {
    let mut f = Fixture::active();
    let tool = Entry::tool("call_1".into(), "AskUserQuestion".into(), ToolKind::Other, ToolStatus::Pending);
    f.feed(&[ready(), added(1, user("hi")), working(), added(2, tool), added(3, ask(Some("call_1"), vec![db()]))]);
    let values = BTreeMap::from([("db".to_string(), FormValue::Text("pg".into()))]);
    f.feed(&[replied(3, QuestionOutcome::Answered { values })]);
    let blocks = f.block_texts();
    assert!(blocks.iter().any(|(entry, _)| *entry == 2), "the call's line again: {blocks:?}");
    let summary = |blocks: &[(u64, BlockBody)], id: u64| {
        blocks.iter().find_map(|(entry, body)| match body {
            BlockBody::Question { summary, .. } if *entry == id => summary.clone(),
            _ => None,
        })
    };
    assert_eq!(summary(&blocks, 3).as_deref(), Some("Database: Postgres"));
    assert!(f.cx.debug_bounds("agent-question-summary").is_some(), "drawn as an item");
    assert!(f.cx.debug_bounds("agent-question 3").is_none(), "the card is gone");
    f.feed(&[
        added(4, ask(None, vec![db()])),
        added(5, ask(None, vec![db()])),
        added(6, ask(None, vec![db()])),
        replied(4, QuestionOutcome::Skipped),
        replied(5, QuestionOutcome::Cancelled),
        replied(6, QuestionOutcome::Withdrawn),
    ]);
    let blocks = f.block_texts();
    assert_eq!(summary(&blocks, 4).as_deref(), Some("Declined"));
    assert_eq!(summary(&blocks, 5).as_deref(), Some("Cancelled"));
    assert_eq!(summary(&blocks, 6).as_deref(), Some("No longer needed"));
}

/// The spec's "A message while a question waits" and "A question that
/// outlived its turn": the placeholder says a message waits, the queue row
/// says what for; after the turn, the usual placeholder.
#[test]
fn the_prompt_input_while_a_question_waits() {
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working()]);
    assert_eq!(f.placeholder(), crate::agent::model::PROMPT_PLACEHOLDER);
    f.feed(&[said(), added(3, ask(None, vec![name()])), Event::Turn { state: TurnState::Blocked }]);
    assert_eq!(f.placeholder(), crate::agent::model::QUESTION_PLACEHOLDER);
    f.feed(&[slot(Slot::waiting("use sqlite"))]);
    assert_eq!(f.queued().map(|row| row.label().to_string()), Some(format!("queued · {QUEUED_UNTIL_ANSWERED}")));
    f.feed(&[slot(Slot::Empty), ended(StopReason::EndTurn)]);
    assert_eq!(f.placeholder(), crate::agent::model::PROMPT_PLACEHOLDER, "a prompt now goes at once");
}

/// G29: a `date` or `date-time` field is a text input with its format as
/// the placeholder; a secret field's input is masked.
#[test]
fn a_date_shows_its_format_and_a_secret_is_masked() {
    let mut f = Fixture::active();
    let mut token = field("token", "Token", false, text(None, None));
    token.secret = true;
    let fields = vec![
        field("when", "When", false, text(None, Some(TextFormat::Date))),
        field("at", "At", false, text(None, Some(TextFormat::DateTime))),
        token,
    ];
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, fields))]);
    let placeholder = |f: &mut Fixture, key: &str| {
        let (Some(input), _) = f.inputs(3, key) else { panic!("{key}'s input") };
        input.read_with(f.cx, |input, _| (input.placeholder().to_string(), input.is_masked()))
    };
    assert_eq!(placeholder(&mut f, "when"), ("YYYY-MM-DD".to_string(), false));
    assert_eq!(placeholder(&mut f, "at"), ("YYYY-MM-DDThh:mm:ssZ".to_string(), false));
    assert_eq!(placeholder(&mut f, "token"), (String::new(), true));
}

/// Decision 6's bounds table: a card's input stops at `MAX_ANSWER_TEXT`
/// (4 KiB), a text field's and an `Other` row's alike, so the draft never
/// holds a value the core would refuse.
#[test]
fn a_cards_inputs_stop_at_the_answer_bound() {
    use crate::agent::transcript::form::MAX_ANSWER_TEXT;
    let mut f = Fixture::active();
    let fields = vec![field("about", "About", false, text(None, None)), db()];
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, fields))]);
    let long = "é".repeat(MAX_ANSWER_TEXT);
    let (Some(about), _) = f.inputs(3, "about") else { panic!("a text field's input") };
    f.type_into(&about, &long);
    let Some(FieldDraft::Text(held)) = f.draft_of(3, "about") else { panic!("a text draft") };
    assert_eq!(held.len(), MAX_ANSWER_TEXT, "whole characters up to the bound");
    f.cx.simulate_input("x");
    f.settle();
    assert_eq!(f.draft_of(3, "about"), Some(FieldDraft::Text(held)), "nothing past it");
    let (Some(typed), _) = f.inputs(3, "db") else { panic!("the Other input") };
    f.type_into(&typed, &"x".repeat(MAX_ANSWER_TEXT + 10));
    let Some(FieldDraft::Single(Some(SingleChoice::Other(other)))) = f.draft_of(3, "db") else { panic!("Other chosen") };
    assert_eq!(other.len(), MAX_ANSWER_TEXT);
}

/// Decision 10's accessibility: the card is a group named by the message;
/// each control is named by its field's label and read required when its
/// field is (gpui 0.3.0 has no `required` setter, so the description says
/// it), an optional one not; once a field's error shows, its control reads
/// it after `Required`.
#[test]
fn the_cards_controls_read_their_required_state_and_errors() {
    use crate::test_support::a11y::{self as tree, A11yTree};
    use brindle_ui::a11y::{REQUIRED, Role};
    let mut f = Fixture::active();
    let systems = FieldKind::Multi { choices: vec![choice("mac", "macOS")], min_items: None, max_items: None, default: Vec::new(), other: None };
    let fields =
        vec![name(), db(), targets(), field("os", "Systems", true, systems), field("ok", "Agree", true, FieldKind::Boolean { default: None })];
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, fields))]);
    tree::activate(f.cx);
    let tree = A11yTree::read(f.cx);
    tree.find(Role::Group, "Which database?");
    let description = |role: Role, name: &str| tree.find(role, name).description.clone();
    assert_eq!(description(Role::TextInput, "Name").as_deref(), Some(REQUIRED), "{}", tree.outline());
    assert_eq!(description(Role::RadioGroup, "Database").as_deref(), Some(REQUIRED));
    assert_eq!(description(Role::CheckBox, "Agree").as_deref(), Some(REQUIRED));
    assert_eq!(description(Role::Group, "Systems").as_deref(), Some(REQUIRED));
    assert_eq!(description(Role::Group, "Targets"), None, "optional");
    assert_eq!(description(Role::TextInput, "Other"), None, "an Other input isn't a field of its own");
    // Leave the name too long, and the select and the multi-select
    // unanswered (a checkbox always holds an answer).
    let (Some(name), _) = f.inputs(3, "name") else { panic!("a text field's input") };
    f.type_into(&name, "Ada Lovelace");
    // The select's group stop is named by its focused row.
    let group = f.view.read_with(f.cx, |view, cx| {
        let stops = view.question_stops(cx);
        let is_db = |stop: &AgentStop| matches!(stop, AgentStop::Question(3, QuestionPart::Option(key, _) | QuestionPart::Field(key)) if key == "db");
        stops.into_iter().find(|(stop, _)| is_db(stop)).map(|(_, handle)| handle)
    });
    let mac = f.question_handle(3, QuestionPart::Option("os".into(), "mac".into()));
    let skip = f.question_handle(3, QuestionPart::Cancel);
    for handle in [group, mac, skip] {
        f.focus(&handle.expect("a stop"));
        f.settle();
    }
    let tree = A11yTree::read(f.cx);
    let description = |role: Role, name: &str| tree.find(role, name).description.clone();
    assert_eq!(
        description(Role::TextInput, "Name").as_deref(),
        Some("Required. Name takes at most 8 characters"),
        "{}",
        tree.outline()
    );
    assert_eq!(description(Role::RadioGroup, "Database").as_deref(), Some("Required. Database is required"));
    assert_eq!(description(Role::Group, "Systems").as_deref(), Some("Required. Systems is required"));
    assert_eq!(description(Role::CheckBox, "Agree").as_deref(), Some(REQUIRED), "a checkbox has no problem");
    assert_eq!(description(Role::Group, "Targets"), None, "optional, so no error");
}

/// A view in an 800-pixel-wide zone, or half of one when split.
fn split_view() -> (Zone, Entity<SplitHost>, Entity<AgentView>, &'static mut VisualTestContext) {
    let mut app = app();
    let zone = Zone::new(None, &mut app);
    let agent = zone.agent.clone();
    let (host, cx) = app.add_window_view(|window, cx| {
        let view = cx.new(|cx| AgentView::new(agent, Theme::default(), None, window, cx));
        SplitHost { view, split: false }
    });
    let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
    activate(cx);
    let view = host.read_with(cx, |host, _| host.view.clone());
    (zone, host, view, cx)
}

/// The spec's "Following focus" and "A narrow zone": the preview is the
/// focused option's, then the chosen one's, beside the options in a wide
/// zone and below them in a narrow one.
#[test]
fn the_preview_follows_focus_then_the_choice_beside_or_below() {
    let (mut zone, host, view, cx) = split_view();
    zone.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, vec![db()]))]);
    settle(cx);
    settle(cx);
    let preview = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.agent.read(cx).model().question_preview(EntryId(3), "db").map(str::to_string))
    };
    assert_eq!(view.read_with(cx, |view, _| view.placement), Placement::Beside);
    assert_eq!(preview(cx), None, "nothing focused or chosen");
    let group = view
        .read_with(cx, |view, cx| view.question_handle(EntryId(3), &QuestionPart::Option("db".into(), "pg".into()), cx))
        .expect("the group");
    cx.update(|window, cx| window.focus(&group, cx));
    settle(cx);
    assert_eq!(preview(cx).as_deref(), Some("Postgres preview"), "the focused row's");
    let list = cx.debug_bounds("choice-preview-list").expect("the list");
    let card = cx.debug_bounds("choice-preview-card").expect("the preview's card");
    assert!(card.left() >= list.right() - px(0.5), "beside: {card:?} after {list:?}");
    cx.simulate_keystrokes("down");
    settle(cx);
    assert_eq!(preview(cx).as_deref(), Some("SQLite preview"), "moved and chosen");
    let prompt = view.read_with(cx, |view, cx| view.focus_handle(cx));
    cx.update(|window, cx| window.focus(&prompt, cx));
    settle(cx);
    assert_eq!(preview(cx).as_deref(), Some("SQLite preview"), "the chosen one's");
    cx.update(|_, cx| {
        host.update(cx, |host, cx| {
            host.split = true;
            cx.notify();
        })
    });
    settle(cx);
    settle(cx);
    assert_eq!(view.read_with(cx, |view, _| view.placement), Placement::Below);
    let list = cx.debug_bounds("choice-preview-list").expect("the list");
    let card = cx.debug_bounds("choice-preview-card").expect("the preview's card");
    assert!(card.top() >= list.bottom() - px(0.5), "below: {card:?} under {list:?}");
}

/// The spec's "Typing another answer" and "A note beside a pick": typing
/// in the `Other` row chooses it and sends the custom key alone; a pick's
/// note goes under the custom key beside it; a multi-select's `Other`
/// text checks its row.
#[test]
fn an_other_answer_and_a_note_go_under_the_custom_key() {
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, vec![db(), targets()]))]);
    assert_eq!(f.question_handle(3, QuestionPart::Note("db".into())), None, "no note box before a pick");
    let (Some(typed), Some(_)) = f.inputs(3, "db") else { panic!("the Other input and the note box") };
    f.type_into(&typed, "Redis");
    assert_eq!(f.draft_of(3, "db"), Some(FieldDraft::Single(Some(SingleChoice::Other("Redis".into())))), "typing chose Other");
    let (Some(bsd), None) = f.inputs(3, "targets") else { panic!("the multi-select's Other input") };
    f.type_into(&bsd, "BSD");
    assert!(matches!(f.draft_of(3, "targets"), Some(FieldDraft::Multi { other: Some(text), .. }) if text == "BSD"), "typing checked Other");
    let (Some(typed), _) = f.inputs(3, "db") else { panic!() };
    let handle = typed.read_with(f.cx, |input, cx| input.focus_handle(cx));
    f.focus(&handle);
    f.calls();
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.calls(), [sent(&[("db_custom", json!("Redis")), ("targets_other", json!("BSD"))])]);

    // A pick, then a note beside it.
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, vec![db()]))]);
    let group = f.question_handle(3, QuestionPart::Option("db".into(), "pg".into())).expect("the group");
    f.focus(&group);
    f.cx.simulate_keystrokes("space");
    f.settle();
    assert!(f.question_handle(3, QuestionPart::Note("db".into())).is_some(), "the note box once picked");
    let (_, Some(note)) = f.inputs(3, "db") else { panic!("the note box") };
    f.type_into(&note, "only for tests");
    f.calls();
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.calls(), [sent(&[("db", json!("pg")), ("db_custom", json!("only for tests"))])]);
}

/// The spec's "The agent's own turn" and "Stop the agent's own turn": the
/// working row reads `<profile> is working`, the stop button shows and
/// stops it, `Stopping…` follows; a question during it holds prompts, and
/// one waiting after it leaves the usual placeholder.
#[test]
fn the_agents_own_turn_shows_its_row_and_stops() {
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), ended(StopReason::EndTurn)]);
    assert_eq!(f.stop_button(), None);
    f.feed(&[Event::AgentTurn { state: AgentTurn::Running }]);
    let row = f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().working_row());
    let Some(WorkingRow::Agent { profile }) = row.clone() else { panic!("the agent's own row: {row:?}") };
    assert_eq!(row.map(|row| row.text().to_string()), Some(format!("{profile} is working")));
    assert!(f.cx.debug_bounds("agent-working").is_some(), "drawn");
    assert!(f.stop_button().is_some(), "the stop button shows");
    f.feed(&[added(2, ask(None, vec![name()]))]);
    assert_eq!(f.placeholder(), crate::agent::model::QUESTION_PLACEHOLDER, "a question during it holds prompts");
    f.feed(&[slot(Slot::waiting("next"))]);
    assert_eq!(f.queued().map(|row| row.label().to_string()), Some(format!("queued · {QUEUED_UNTIL_ANSWERED}")));
    f.feed(&[slot(Slot::Empty)]);
    f.calls();
    let stop = f.stop_button().expect("the stop button");
    f.focus(&stop);
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.calls(), [Call::Cancel]);
    f.feed(&[Event::AgentTurn { state: AgentTurn::Stopping }, replied(2, QuestionOutcome::Cancelled)]);
    let row = f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().working_row());
    assert_eq!(row, Some(WorkingRow::Stopping));
    f.feed(&[Event::AgentTurn { state: AgentTurn::Idle }]);
    assert_eq!(f.stop_button(), None, "over");
    f.feed(&[added(3, ask(None, vec![name()]))]);
    assert_eq!(f.placeholder(), crate::agent::model::PROMPT_PLACEHOLDER, "a question after the turn leaves the usual one");
}
