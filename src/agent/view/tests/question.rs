//! A question's card, its summary row, the prompt input while it waits,
//! and the agent's own turn, in a GPUI test window (OpenSpec change
//! `agents-form-elicitation`, tasks 5.2 to 5.7).

use std::collections::BTreeMap;

use brindle_remote_protocol::client::Reply;
use brindle_ui::TextInput;
use serde_json::json;

use super::*;
use crate::agent::model::{self, FieldDraft, Placement, QUEUED_UNTIL_ANSWERED, QuestionStep, SingleChoice, StepMark};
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

/// A three-field form: the required text `name`, the required select `db`
/// and the optional multi-select `targets`.
fn three() -> Vec<Field> {
    vec![name(), db(), targets()]
}

fn at(key: &str) -> Option<QuestionStep> {
    Some(QuestionStep::Field(key.into()))
}

impl Fixture {
    /// The step question `entry` shows.
    fn step(&mut self, entry: u64) -> Option<QuestionStep> {
        self.view.read_with(self.cx, |view, cx| view.agent.read(cx).model().question_step(EntryId(entry)).cloned())
    }

    /// Presses tab `times` times from where focus is, noting each stop.
    fn walk(&mut self, times: usize) -> Vec<String> {
        (0..times)
            .map(|_| {
                self.cx.simulate_keystrokes("tab");
                self.stop().unwrap_or_default()
            })
            .collect()
    }

    /// Presses `keys` and lets what follows settle.
    fn keys(&mut self, keys: &'static str) {
        self.cx.simulate_keystrokes(keys);
        self.settle();
    }

    /// The step tabs of question `entry`, as the model gives them.
    fn tabs_of(&mut self, entry: u64) -> Option<model::StepTabs> {
        self.view.read_with(self.cx, |view, cx| view.agent.read(cx).model().question_step_tabs(EntryId(entry)))
    }

    /// Focuses stop `part` of question `entry` and fails when it isn't one.
    fn focus_part(&mut self, entry: u64, part: QuestionPart) {
        let handle = self.question_handle(entry, part.clone()).unwrap_or_else(|| panic!("{part} isn't a stop"));
        self.focus(&handle);
    }
}

/// A one-field form's focus for its input: `name` typed with `text`.
fn type_name(f: &mut Fixture, text: &str) {
    let (Some(name), _) = f.inputs(3, "name") else { panic!("a text field's input") };
    f.type_into(&name, text);
}

/// Decision 7, "Into a question": the card's stops come after the
/// permissions' (none here): the step tabs, the step's controls, `Back`
/// while enabled, `Next`, then `Cancel`; a hidden field is no stop.
#[test]
fn tab_walks_the_steps_tabs_controls_and_buttons_then_out() {
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, three()))]);
    assert_eq!(f.walk(4), ["question:3:tab:name", "question:3:field:name", "question:3:next", "question:3:cancel"]);
    assert_eq!(f.question_handle(3, QuestionPart::Back), None, "disabled on the first step");
    assert_eq!(f.question_handle(3, QuestionPart::Field("db".into())), None, "no hidden field is a stop");
    assert_eq!(f.question_handle(3, QuestionPart::Option("db".into(), "pg".into())), None);
    let out = f.walk(1);
    assert!(out.iter().all(|stop| !stop.starts_with("question:3")), "out of the card: {out:?}");
    f.focus_part(3, QuestionPart::Cancel);
    f.keys("shift-tab shift-tab shift-tab");
    assert_eq!(f.stop().as_deref(), Some("question:3:tab:name"), "shift-tab reverses");

    // A later step: `Back` comes before `Next`, the select's group and its
    // `Other` input are the controls.
    f.press("question:3:tab:db");
    assert_eq!(f.step(3), at("db"));
    f.focus_part(3, QuestionPart::Cancel);
    f.keys("shift-tab shift-tab shift-tab shift-tab shift-tab");
    assert_eq!(f.stop().as_deref(), Some("question:3:tab:db"), "back from Cancel through the controls");
    assert_eq!(
        f.walk(5),
        ["question:3:option:db=pg", "question:3:other:db", "question:3:back", "question:3:next", "question:3:cancel"]
    );

    // `Review`: the rows, `Back`, `Submit`, `Cancel`.
    f.press("question:3:review");
    f.focus_part(3, QuestionPart::ReviewTab);
    assert_eq!(
        f.walk(6),
        [
            "question:3:row:name",
            "question:3:row:db",
            "question:3:row:targets",
            "question:3:back",
            "question:3:submit",
            "question:3:cancel"
        ]
    );
}

/// Decision 7: a one-field card has no step tabs, no `Back` and no `Next`:
/// its field, `Submit`, `Cancel`, then out.
#[test]
fn a_one_field_card_has_its_field_submit_and_cancel() {
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, vec![name()]))]);
    assert_eq!(f.walk(3), ["question:3:field:name", "question:3:submit", "question:3:cancel"]);
    assert!(f.tabs_of(3).is_none(), "no tab list");
    for part in [QuestionPart::Back, QuestionPart::Next] {
        assert_eq!(f.question_handle(3, part), None);
    }
    let out = f.walk(1);
    assert!(out.iter().all(|stop| !stop.starts_with("question:3")), "out of the card: {out:?}");
    let draws = f.hit_names();
    for name in ["question:3:cancel", "question:3:submit", "question:3:field:name"] {
        assert!(draws.iter().any(|drawn| drawn == name), "{name} in {draws:?}");
    }
    for name in ["question:3:back", "question:3:next", "question:3:review"] {
        assert!(!draws.iter().any(|drawn| drawn == name), "{name} isn't drawn: {draws:?}");
    }
}

/// Decision 10: the review step's tab is `review` and a field's `tab:KEY`,
/// so a field keyed `review` has a tab of its own beside it.
#[test]
fn a_field_keyed_review_has_its_own_tab_beside_the_review_steps() {
    let mut f = Fixture::active();
    let review = field("review", "Review it", true, text(None, None));
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, vec![name(), review]))]);
    let draws = f.hit_names();
    for tab in ["question:3:tab:name", "question:3:tab:review", "question:3:review"] {
        assert_eq!(draws.iter().filter(|drawn| *drawn == tab).count(), 1, "{tab} once in {draws:?}");
    }
    f.press("question:3:tab:review");
    assert_eq!(f.step(3), at("review"), "the field's tab shows the field");
    f.press("question:3:review");
    assert_eq!(f.step(3), Some(QuestionStep::Review), "the step's tab shows the review");
}

/// Decision 7, a select's stops: a pick shows the note box, a stop after the
/// `Other` input.
#[test]
fn a_selects_pick_adds_the_note_box_to_the_steps_stops() {
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, vec![db()]))]);
    assert_eq!(f.walk(3), ["question:3:option:db=pg", "question:3:other:db", "question:3:submit"]);
    f.focus_part(3, QuestionPart::Option("db".into(), "pg".into()));
    f.keys("down");
    assert_eq!(f.stop().as_deref(), Some("question:3:option:db=sqlite"), "the arrows choose");
    assert!(f.question_handle(3, QuestionPart::Note("db".into())).is_some());
}

/// Decision 6, "Escape leaves the card and never declines": escape in a
/// field on the second step focuses the prompt input, sends nothing and
/// keeps the step and the values; on a one-field card the question stays
/// waiting.
#[test]
fn escape_in_the_card_leaves_it_and_declines_nothing() {
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, three()))]);
    type_name(&mut f, "Ada");
    f.press("question:3:tab:db");
    f.focus_part(3, QuestionPart::Option("db".into(), "pg".into()));
    f.keys("down");
    f.calls();
    f.keys("escape");
    assert_eq!(f.calls(), [], "nothing sent");
    let prompt = f.prompt_handle();
    assert_eq!(f.focused(), Some(prompt), "focus is on the prompt input");
    assert_eq!(f.step(3), at("db"), "the step is kept");
    assert_eq!(f.draft_of(3, "name"), Some(FieldDraft::Text("Ada".into())));
    assert!(matches!(f.draft_of(3, "db"), Some(FieldDraft::Single(Some(SingleChoice::Option { .. })))), "the pick is kept");
    f.cx.update(|_, cx| {
        let waiting = f.view.read(cx).agent.read(cx).model().waiting_questions();
        assert_eq!(waiting, [EntryId(3)], "still waiting");
    });

    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, vec![name()]))]);
    type_name(&mut f, "Ada");
    f.calls();
    f.keys("escape");
    assert_eq!(f.calls(), [], "a one-field card isn't declined by escape");
    assert_eq!(f.focused(), Some(f.prompt_handle()));
    assert!(f.cx.debug_bounds("agent-question 3").is_some(), "its card still waits");
}

/// Decision 4, "While an input method composes, every key is none", and the
/// spec's "Escape in a question card": escape and the step keys, bound
/// actions of the card, leave a composition alone, from a text field and
/// from a select's `Other` input; once it ends they act.
#[test]
fn escape_and_the_step_keys_while_composing_only_belong_to_the_composition() {
    use gpui::EntityInputHandler as _;
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, three()))]);
    let compose = |f: &mut Fixture, input: &Entity<TextInput>| {
        let handle = input.read_with(f.cx, |input, cx| input.focus_handle(cx));
        f.focus(&handle);
        f.cx.update(|window, cx| input.update(cx, |input, cx| input.replace_and_mark_text_in_range(None, "e", None, window, cx)));
        assert!(input.read_with(f.cx, |input, _| input.composing()), "composing");
        handle
    };
    f.calls();

    let (Some(name), _) = f.inputs(3, "name") else { panic!("a text field's input") };
    let handle = compose(&mut f, &name);
    for keys in ["escape", "ctrl-pagedown", "ctrl-pageup"] {
        f.keys(keys);
        assert_eq!(f.focused(), Some(handle.clone()), "{keys} leaves focus in the input");
        assert_eq!(f.step(3), at("name"), "{keys} keeps the step");
    }

    f.press("question:3:tab:db");
    let (Some(typed), _) = f.inputs(3, "db") else { panic!("the select's Other input") };
    let handle = compose(&mut f, &typed);
    for keys in ["escape", "ctrl-pagedown", "ctrl-pageup"] {
        f.keys(keys);
        assert_eq!(f.focused(), Some(handle.clone()), "{keys} leaves focus in the Other input");
        assert_eq!(f.step(3), at("db"), "{keys} keeps the step");
    }
    assert_eq!(f.calls(), [], "nothing sent");

    // The compositions committed (the card holds both), the same keys act.
    f.cx.update(|window, cx| typed.update(cx, |input, cx| input.unmark_text(window, cx)));
    f.cx.update(|window, cx| name.update(cx, |input, cx| input.unmark_text(window, cx)));
    f.keys("ctrl-pagedown");
    assert_eq!(f.step(3), at("targets"));
    f.keys("escape");
    let prompt = f.prompt_handle();
    assert_eq!(f.focused(), Some(prompt));
}

/// Decision 2 and decision 1's single step, "Out of bounds" and "Required
/// and empty": on a one-field card `Submit` is never disabled; a press on it
/// or enter on an invalid field sends nothing, shows the error and keeps
/// focus in the field; enter in a valid field sends one accept.
#[test]
fn a_one_field_cards_submit_checks_and_enter_submits() {
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, vec![name()]))]);
    assert!(f.cx.debug_bounds("field-error").is_none(), "no error before the field is left");
    type_name(&mut f, "Ada Lovelace");
    assert!(f.cx.debug_bounds("field-error").is_none(), "still in the field");
    f.calls();
    f.keys("enter");
    assert_eq!(f.calls(), [], "enter sends nothing while the field breaks its rules");
    assert!(f.cx.debug_bounds("field-error").is_some(), "its error shows");
    assert_eq!(f.stop().as_deref(), Some("question:3:field:name"), "focus stays in the field");
    f.press("question:3:submit");
    assert_eq!(f.calls(), [], "a press on Submit sends nothing either");
    assert_eq!(f.stop().as_deref(), Some("question:3:field:name"), "a press puts focus back in the field");
    assert!(f.question_handle(3, QuestionPart::Submit).is_some(), "Submit is never disabled");
    f.keys("ctrl-a backspace");
    f.cx.simulate_input("Ada");
    f.settle();
    assert!(f.cx.debug_bounds("field-error").is_none(), "fixed");
    f.calls();
    f.keys("enter");
    assert_eq!(f.calls(), [sent(&[("name", json!("Ada"))])]);
}

/// The spec's "Tab to a question below the view" and "Scrolled away": tab
/// from the prompt reveals the card with its step tabs focused on the first
/// step's tab, a tab more reaching its field; scrolled out of view, focus
/// goes back to the prompt and the typed value stays.
#[test]
fn a_focused_question_control_is_revealed_and_given_back() {
    let mut f = Fixture::active();
    long_turn(&mut f);
    for _ in 0..3 {
        page_up(&mut f);
    }
    f.feed(&[added(22, ask(None, three()))]);
    let block = f.question_block(22).expect("waiting");
    assert_eq!(drawn(&mut f, block).0, None, "below the view");
    f.cx.simulate_keystrokes("tab");
    f.settle();
    assert_eq!(f.stop().as_deref(), Some("question:22:tab:name"));
    let (bounds, viewport) = drawn(&mut f, block);
    let bounds = bounds.expect("revealed");
    assert!(bounds.top() >= viewport.top() - px(0.5) && bounds.top() < viewport.bottom(), "{bounds:?} in {viewport:?}");
    f.cx.simulate_keystrokes("tab");
    f.settle();
    assert_eq!(f.stop().as_deref(), Some("question:22:field:name"));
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
    f.press("question:3:tab:db");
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
    // One step's field at a time: show it with a press on its tab, then
    // read its control's description.
    let described = |f: &mut Fixture, key: &str, role: Role, name: &str| {
        f.press(&format!("question:3:tab:{key}"));
        let tree = A11yTree::read(f.cx);
        tree.try_find(role, name).unwrap_or_else(|| panic!("{role:?} {name}: {}", tree.outline())).description.clone()
    };
    A11yTree::read(f.cx).find(Role::Group, "Which database?");
    assert_eq!(described(&mut f, "name", Role::TextInput, "Name").as_deref(), Some(REQUIRED));
    assert_eq!(described(&mut f, "db", Role::RadioGroup, "Database").as_deref(), Some(REQUIRED));
    assert_eq!(A11yTree::read(f.cx).find(Role::TextInput, "Other").description, None, "an Other input isn't a field of its own");
    assert_eq!(described(&mut f, "ok", Role::CheckBox, "Agree").as_deref(), Some(REQUIRED));
    assert_eq!(described(&mut f, "os", Role::Group, "Systems").as_deref(), Some(REQUIRED));
    assert_eq!(described(&mut f, "targets", Role::Group, "Targets"), None, "optional");
    // Leave the name too long, and the select and the multi-select
    // unanswered (a checkbox always holds an answer); every field has been
    // left, so each problem shows.
    f.press("question:3:tab:name");
    let (Some(name), _) = f.inputs(3, "name") else { panic!("a text field's input") };
    f.type_into(&name, "Ada Lovelace");
    assert_eq!(
        described(&mut f, "name", Role::TextInput, "Name").as_deref(),
        Some("Required. Name takes at most 8 characters")
    );
    assert_eq!(described(&mut f, "db", Role::RadioGroup, "Database").as_deref(), Some("Required. Database is required"));
    assert_eq!(described(&mut f, "os", Role::Group, "Systems").as_deref(), Some("Required. Systems is required"));
    assert_eq!(described(&mut f, "ok", Role::CheckBox, "Agree").as_deref(), Some(REQUIRED), "a checkbox has no problem");
    assert_eq!(described(&mut f, "targets", Role::Group, "Targets"), None, "optional, so no error");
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
    f.press("question:3:tab:targets");
    let (Some(bsd), None) = f.inputs(3, "targets") else { panic!("the multi-select's Other input") };
    f.type_into(&bsd, "BSD");
    assert!(matches!(f.draft_of(3, "targets"), Some(FieldDraft::Multi { other: Some(text), .. }) if text == "BSD"), "typing checked Other");
    // Submit from `Review`.
    f.press("question:3:review");
    f.calls();
    f.press("question:3:submit");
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

/// Antigravity's question `n`, as the helper shows its form: `q<n>` with
/// four options, its `q<n>_other` text field folded in as the `Other` row
/// (a multi-select for every second question).
fn agy_question(n: usize) -> Field {
    let title = format!("Question {n} of the form?");
    let choices = vec![choice("1", "Blue"), choice("2", "Green"), choice("3", "Red"), choice("4", "Purple")];
    let other = Some(OtherAnswer { key: format!("q{n}_other"), title: "Other".into(), description: None });
    let kind = if n % 2 == 1 {
        FieldKind::Single { choices, default: None, other }
    } else {
        FieldKind::Multi { choices, min_items: None, max_items: None, default: Vec::new(), other }
    };
    field(&format!("q{n}"), &title, false, kind)
}

/// The spec's "Antigravity's `Other`": six questions, each with its
/// `Other` text field folded in, are six pages and a review page, not
/// twelve and a review; no page is the repeated question behind a prefix,
/// the tabs and the review rows name the questions alone, and the
/// `Other` row is the last row of its question's page, as Claude's is.
#[test]
fn six_questions_with_their_other_fields_are_six_pages_and_a_review() {
    use crate::test_support::a11y::{self as tree, A11yTree};
    use brindle_ui::a11y::Role;
    let mut f = Fixture::active();
    let fields: Vec<Field> = (1..=6).map(agy_question).collect();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, fields))]);
    let steps: Vec<QuestionStep> = (1..=6).map(|n| QuestionStep::Field(format!("q{n}"))).chain([QuestionStep::Review]).collect();
    assert_eq!(f.step(3), steps.first().cloned());
    let counter = f.tabs_of(3).map(|tabs| (tabs.tabs.len(), tabs.counter.words()));
    assert_eq!(counter, Some((7, "1 of 6".to_string())));
    tree::activate(f.cx);
    let read = A11yTree::read(f.cx);
    let tabs: Vec<&str> = read.with_role(Role::Tab).iter().map(|node| node.name()).collect();
    let expected: Vec<String> = (1..=6).map(|n| format!("Question {n} of the form?")).chain(["Review".to_string()]).collect();
    assert_eq!(tabs, expected.iter().map(String::as_str).collect::<Vec<_>>(), "{}", read.outline());
    // The first page is the question with its `Other` row last, and the
    // text field that was folded in has no input of its own.
    assert!(read.try_find(Role::RadioGroup, "Question 1 of the form?").is_some(), "{}", read.outline());
    assert!(read.try_find(Role::TextInput, "Other").is_some(), "the Other row's input: {}", read.outline());
    assert!(read.with_role(Role::TextInput).iter().all(|node| node.name() != "q1_other"), "{}", read.outline());
    assert_eq!(f.inputs(3, "q1_other"), (None, None), "no field of its own");
    // Next goes to the second question, not to a page for `q1_other`.
    f.press("question:3:next");
    assert_eq!(f.step(3), at("q2"));
    f.press("question:3:review");
    tree::activate(f.cx);
    let read = A11yTree::read(f.cx);
    let rows: Vec<&str> = read.with_role(Role::Button).iter().map(|node| node.name()).filter(|name| name.contains(": ")).collect();
    let expected: Vec<String> = (1..=6).map(|n| format!("Question {n} of the form?: No answer")).collect();
    assert_eq!(rows, expected.iter().map(String::as_str).collect::<Vec<_>>(), "{}", read.outline());
}

/// Antigravity's three captured replies, from the card as a person fills
/// it (`antigravity-1.6.1-question-form-1` to `-3`): picks alone, `Other`
/// alone with no pick, a single choice's pick with its note in `Other`, and
/// a multi-select's picks beside its `Other` text, each under the keys
/// the agent took; what is sent is what the page shows, and the review
/// row and the summary read it as Claude's do.
#[test]
fn antigravitys_picks_other_alone_and_a_pick_with_other_are_sent_under_both_keys() {
    let two = || vec![agy_question(1), agy_question(2)];
    let start = |f: &mut Fixture| f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, two()))]);
    let pick = |f: &mut Fixture, key: &str, value: &str| {
        f.focus_part(3, QuestionPart::Option(key.into(), value.into()));
        f.keys("space");
    };
    let submit = |f: &mut Fixture| {
        f.press("question:3:review");
        f.calls();
        f.press("question:3:submit");
        f.calls()
    };

    // Picks alone: no `Other` key at all.
    let mut f = Fixture::active();
    start(&mut f);
    pick(&mut f, "q1", "1");
    f.press("question:3:tab:q2");
    pick(&mut f, "q2", "1");
    pick(&mut f, "q2", "2");
    assert_eq!(submit(&mut f), [sent(&[("q1", json!("1")), ("q2", json!(["1", "2"]))])]);

    // `Other` alone on the single choice (no pick sent), and a multi-select's
    // pick beside its `Other`.
    let mut f = Fixture::active();
    start(&mut f);
    let (Some(typed), Some(_)) = f.inputs(3, "q1") else { panic!("the Other input and the note box") };
    f.type_into(&typed, "teal");
    assert_eq!(f.draft_of(3, "q1"), Some(FieldDraft::Single(Some(SingleChoice::Other("teal".into())))));
    f.press("question:3:tab:q2");
    pick(&mut f, "q2", "1");
    let (Some(otter), None) = f.inputs(3, "q2") else { panic!("the multi-select's Other input") };
    f.type_into(&otter, "otter");
    assert_eq!(
        submit(&mut f),
        [sent(&[("q1_other", json!("teal")), ("q2", json!(["1"])), ("q2_other", json!("otter"))])]
    );

    // A pick and its `Other` on the single choice: the note beside the pick.
    let mut f = Fixture::active();
    start(&mut f);
    pick(&mut f, "q1", "1");
    let (_, Some(note)) = f.inputs(3, "q1") else { panic!("the note box") };
    f.type_into(&note, "teal");
    f.press("question:3:tab:q2");
    pick(&mut f, "q2", "1");
    f.press("question:3:review");
    {
        use crate::test_support::a11y::{self as tree, A11yTree};
        use brindle_ui::a11y::Role;
        tree::activate(f.cx);
        let read = A11yTree::read(f.cx);
        let rows: Vec<&str> = read.with_role(Role::Button).iter().map(|node| node.name()).filter(|name| name.contains(": ")).collect();
        assert_eq!(rows, ["Question 1 of the form?: Blue (note: teal)", "Question 2 of the form?: Blue"], "{}", read.outline());
    }
    assert_eq!(submit(&mut f), [sent(&[("q1", json!("1")), ("q1_other", json!("teal")), ("q2", json!(["1"]))])]);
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

/// `agents-question-steps` 4.1: a stepped card draws its first field only,
/// the tabs (a field with no title is `Question 2`), the counter, `Cancel`
/// at the footer's start and a disabled `Back` and `Next` at its end.
#[test]
fn a_stepped_card_draws_one_step_its_tabs_counter_and_footer() {
    use crate::test_support::a11y::{self as tree, A11yTree};
    use brindle_ui::a11y::Role;
    let mut f = Fixture::active();
    let untitled = Field { title: None, ..field("size", "Size", false, text(None, None)) };
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, vec![name(), untitled, targets()]))]);
    tree::activate(f.cx);
    let read = A11yTree::read(f.cx);
    let tabs: Vec<&str> = read.with_role(Role::Tab).iter().map(|node| node.name()).collect();
    assert_eq!(tabs, ["Name", "Question 2", "Targets", "Review"], "{}", read.outline());
    assert_eq!(read.find(Role::TabPanel, "Name").description.as_deref(), Some("1 of 3"));
    assert!(read.try_find(Role::TextInput, "Name").is_some(), "the first field");
    assert!(read.try_find(Role::Group, "Targets").is_none(), "no other field is drawn");
    let (cancel, back, next) = (f.hit_or_panic("question:3:cancel"), f.hit_or_panic("question:3:back"), f.hit_or_panic("question:3:next"));
    assert!(cancel.x < back.x && back.x < next.x, "Cancel first, then Back and Next: {cancel:?} {back:?} {next:?}");
    assert!(!read.find(Role::Button, "Back").offers("Click"), "Back is disabled on the first step");
    assert!(read.find(Role::Button, "Next").offers("Click"));
    assert!(read.try_find(Role::Button, "Submit").is_none() && read.try_find(Role::Button, "Skip").is_none());
    let counter = f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().question_step_tabs(EntryId(3)).map(|tabs| tabs.counter.words()));
    assert_eq!(counter.as_deref(), Some("1 of 3"));
    assert!(f.cx.debug_bounds("field-description").is_some(), "the counter is drawn");

    // The last field's step draws `Next`, never `Submit`.
    f.press("question:3:tab:targets");
    let read = A11yTree::read(f.cx);
    assert!(read.try_find(Role::Button, "Next").is_some() && read.try_find(Role::Button, "Submit").is_none(), "{}", read.outline());
    assert!(read.find(Role::Button, "Back").offers("Click"), "enabled now");
    assert_eq!(read.find(Role::TabPanel, "Targets").description.as_deref(), Some("3 of 3"));
}

/// `Review` draws a row per field (`No answer`, an error), `Cancel`, `Back`
/// and `Submit`, and no `Next`.
#[test]
fn the_review_step_draws_its_rows_and_buttons() {
    use crate::test_support::a11y::{self as tree, A11yTree};
    use brindle_ui::a11y::Role;
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, three()))]);
    type_name(&mut f, "Ada");
    f.press("question:3:review");
    tree::activate(f.cx);
    let read = A11yTree::read(f.cx);
    let rows: Vec<&str> = read.with_role(Role::Button).iter().map(|node| node.name()).filter(|name| name.contains(": ")).collect();
    assert_eq!(rows, ["Name: Ada", "Database: Required", "Targets: No answer"], "{}", read.outline());
    assert!(read.find(Role::TabPanel, "Review").description.as_deref() == Some("1 of 3 answered"), "{}", read.outline());
    let list = read.with_role(Role::List);
    assert_eq!(list.len(), 1, "one list of rows");
    for name in ["Back", "Submit", "Cancel"] {
        assert!(read.try_find(Role::Button, name).is_some(), "{name}");
    }
    assert!(read.try_find(Role::Button, "Next").is_none());
    assert!(f.cx.debug_bounds("field-error").is_some(), "a problem is a field error under its row");
}

/// `Next` and enter in a text input move to the next step and focus its
/// first control, sending nothing; enter on a single-select and on a
/// checkbox move on; enter on the last field shows `Review`, focus on its
/// first row.
#[test]
fn next_and_enter_move_on_focus_the_first_control_and_send_nothing() {
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, three()))]);
    type_name(&mut f, "Ada");
    f.calls();
    f.keys("enter");
    assert_eq!(f.step(3), at("db"));
    assert_eq!(f.stop().as_deref(), Some("question:3:option:db=pg"), "the select's first row");
    // Enter on the select: it holds until something is chosen, then moves.
    f.keys("enter");
    assert_eq!(f.step(3), at("db"), "a select with no pick holds");
    f.keys("space");
    f.keys("enter");
    assert_eq!(f.step(3), at("targets"));
    assert_eq!(f.stop().as_deref(), Some("question:3:option:targets=linux"), "the multi-select's first checkbox");
    // Enter on a checkbox moves on, to `Review`, focus on its first row.
    f.keys("enter");
    assert_eq!(f.step(3), Some(QuestionStep::Review));
    assert_eq!(f.stop().as_deref(), Some("question:3:row:name"));
    assert_eq!(f.calls(), [], "nothing was sent");
    // A press on `Next` is the same move.
    f.press("question:3:back");
    assert_eq!(f.step(3), at("targets"));
    f.press("question:3:back");
    f.press("question:3:back");
    assert_eq!(f.step(3), at("name"));
    f.press("question:3:next");
    assert_eq!(f.step(3), at("db"));
    assert_eq!(f.stop().as_deref(), Some("question:3:option:db=pg"));
}

/// `Next` on a required empty field shows its error and keeps focus; an
/// optional empty field passes.
#[test]
fn next_holds_on_a_required_empty_field_and_passes_an_optional_one() {
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, three()))]);
    assert!(f.cx.debug_bounds("field-error").is_none());
    f.press("question:3:next");
    assert_eq!(f.step(3), at("name"), "the step stays");
    assert!(f.cx.debug_bounds("field-error").is_some(), "its error shows");
    assert_eq!(f.stop().as_deref(), Some("question:3:field:name"), "focus is in the field");
    f.keys("enter");
    assert_eq!(f.step(3), at("name"), "enter holds too");
    assert_eq!(f.stop().as_deref(), Some("question:3:field:name"));
    // An optional field left empty passes.
    f.press("question:3:tab:targets");
    f.keys("enter");
    assert_eq!(f.step(3), Some(QuestionStep::Review));
    assert_eq!(f.calls().iter().filter(|call| matches!(call, Call::Reply(..))).count(), 0);
}

/// `Back` shows the previous field with its value and focuses it; from
/// `Review` it shows the last field.
#[test]
fn back_shows_the_previous_field_with_its_value_and_from_review_the_last() {
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, three()))]);
    type_name(&mut f, "Ada");
    f.press("question:3:next");
    assert_eq!(f.step(3), at("db"));
    f.press("question:3:back");
    assert_eq!(f.step(3), at("name"));
    assert_eq!(f.stop().as_deref(), Some("question:3:field:name"), "focused");
    let (Some(input), _) = f.inputs(3, "name") else { panic!("a text field's input") };
    assert_eq!(input.read_with(f.cx, |input, _| input.text().to_string()), "Ada", "its value");
    f.press("question:3:review");
    f.press("question:3:back");
    assert_eq!(f.step(3), at("targets"), "the last field");
}

/// Ctrl-pagedown and ctrl-pageup from a text input, a choice and a button
/// move and focus the step, wrap at both ends, pass an invalid field (its
/// tab then marked), and send nothing.
#[test]
fn ctrl_page_keys_step_from_any_control_wrapping_and_passing_an_invalid_field() {
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, three()))]);
    f.calls();
    f.focus_part(3, QuestionPart::Field("name".into()));
    f.keys("ctrl-pagedown");
    assert_eq!(f.step(3), at("db"), "from a text input, past the invalid field");
    assert_eq!(f.stop().as_deref(), Some("question:3:option:db=pg"));
    let mark = f.tabs_of(3).map(|tabs| tabs.tabs[0].clone());
    assert!(matches!(mark, Some(model::StepTab::Field { mark: StepMark::Invalid, .. })), "{mark:?}");
    f.keys("ctrl-pagedown");
    assert_eq!(f.step(3), at("targets"), "from a choice");
    f.focus_part(3, QuestionPart::Next);
    f.keys("ctrl-pagedown");
    assert_eq!(f.step(3), Some(QuestionStep::Review), "from a button");
    f.keys("ctrl-pagedown");
    assert_eq!(f.step(3), at("name"), "wraps to the first");
    assert_eq!(f.stop().as_deref(), Some("question:3:field:name"));
    f.keys("ctrl-pageup");
    assert_eq!(f.step(3), Some(QuestionStep::Review), "wraps to the last");
    assert_eq!(f.stop().as_deref(), Some("question:3:row:name"));
    f.keys("ctrl-pageup");
    assert_eq!(f.step(3), at("targets"));
    assert_eq!(f.calls(), [], "nothing sent");
}

/// Right, left, home and end on the step tabs show the step and keep focus
/// on the tabs; enter and space on a tab focus its first control (or
/// `Review`'s first row); a click on a tab shows and focuses its step.
#[test]
fn the_step_tabs_keys_show_a_step_and_enter_or_a_click_goes_in() {
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, three()))]);
    f.focus_part(3, QuestionPart::Tab("name".into()));
    f.keys("right");
    assert_eq!(f.step(3), at("db"));
    assert_eq!(f.stop().as_deref(), Some("question:3:tab:db"), "focus stays on the tabs");
    f.keys("end");
    assert_eq!(f.step(3), Some(QuestionStep::Review));
    assert_eq!(f.stop().as_deref(), Some("question:3:review"));
    f.keys("left");
    assert_eq!(f.step(3), at("targets"));
    f.keys("home");
    assert_eq!(f.step(3), at("name"));
    assert_eq!(f.stop().as_deref(), Some("question:3:tab:name"));
    f.keys("enter");
    assert_eq!(f.stop().as_deref(), Some("question:3:field:name"), "enter goes into the step");
    f.focus_part(3, QuestionPart::Tab("name".into()));
    f.keys("space");
    assert_eq!(f.stop().as_deref(), Some("question:3:field:name"), "so does space");
    f.focus_part(3, QuestionPart::Tab("name".into()));
    f.keys("end");
    f.keys("enter");
    assert_eq!(f.stop().as_deref(), Some("question:3:row:name"), "on Review, its first row");
    f.press("question:3:tab:db");
    assert_eq!(f.step(3), at("db"));
    assert_eq!(f.stop().as_deref(), Some("question:3:option:db=pg"), "a click shows and focuses its step");
}

/// A digit chooses the Nth option of a single-select and stays on the step;
/// one choosing `Other` focuses its input, whose own digits are text; a
/// digit on a multi-select toggles and focuses the Nth checkbox, and down
/// moves between its checkboxes.
#[test]
fn digits_and_arrows_choose_and_toggle_on_a_step() {
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, vec![db(), targets()]))]);
    f.focus_part(3, QuestionPart::Option("db".into(), "pg".into()));
    f.keys("2");
    assert_eq!(f.draft_of(3, "db").map(|draft| matches!(draft, FieldDraft::Single(Some(SingleChoice::Option { ref value, .. })) if value == "sqlite")), Some(true));
    assert_eq!(f.step(3), at("db"), "the step stays");
    f.keys("3");
    assert_eq!(f.stop().as_deref(), Some("question:3:other:db"), "the Other row's input has focus");
    f.cx.simulate_input("42");
    f.settle();
    assert_eq!(f.draft_of(3, "db"), Some(FieldDraft::Single(Some(SingleChoice::Other("42".into())))), "digits typed there are text");
    f.press("question:3:tab:targets");
    f.keys("2");
    assert!(matches!(f.draft_of(3, "targets"), Some(FieldDraft::Multi { checked, .. }) if checked.contains("windows")));
    assert_eq!(f.stop().as_deref(), Some("question:3:option:targets=windows"), "focus follows the toggle");
    f.keys("up");
    assert_eq!(f.stop().as_deref(), Some("question:3:option:targets=linux"));
    f.keys("down down");
    assert_eq!(f.stop().as_deref(), Some("question:3:other-row:targets"), "down reaches the Other checkbox");
}

/// Enter and a click on a review row show its field focused; `Submit` on
/// `Review` sends one accept with every value; with an invalid field it
/// sends nothing and focuses that row with its error.
#[test]
fn review_rows_jump_and_submit_sends_every_value_or_holds_on_a_row() {
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, three()))]);
    type_name(&mut f, "Ada");
    f.press("question:3:review");
    f.calls();
    f.press("question:3:submit");
    assert_eq!(f.calls(), [], "a field breaks its rules");
    assert_eq!(f.step(3), Some(QuestionStep::Review));
    assert_eq!(f.stop().as_deref(), Some("question:3:row:db"), "the first invalid row has focus");
    assert!(f.cx.debug_bounds("field-error").is_some(), "with its error");
    f.keys("enter");
    assert_eq!(f.step(3), at("db"), "enter on a row shows its field");
    assert_eq!(f.stop().as_deref(), Some("question:3:option:db=pg"));
    f.keys("space");
    f.press("question:3:review");
    f.press("question:3:row:name");
    assert_eq!(f.step(3), at("name"), "a click on a row does too");
    assert_eq!(f.stop().as_deref(), Some("question:3:field:name"));
    f.press("question:3:review");
    f.calls();
    f.press("question:3:submit");
    assert_eq!(f.calls(), [sent(&[("name", json!("Ada")), ("db", json!("pg"))])], "one accept with every value");
}

/// `Cancel` (a click, enter and space on it) on a middle step, on `Review`
/// and on a one-field card sends a decline, and its summary row reads
/// `Declined`.
#[test]
fn cancel_declines_from_a_middle_step_review_and_a_one_field_card() {
    for (fields, step) in [(three(), "db"), (three(), "review"), (vec![name()], "name")] {
        for how in ["click", "enter", "space"] {
            let mut f = Fixture::active();
            f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, fields.clone()))]);
            if step == "review" {
                f.press("question:3:review");
            } else if step != "name" {
                f.press(&format!("question:3:tab:{step}"));
            }
            f.calls();
            match how {
                "click" => f.press("question:3:cancel"),
                "enter" | "space" => {
                    f.focus_part(3, QuestionPart::Cancel);
                    f.keys(if how == "enter" { "enter" } else { "space" });
                }
                _ => unreachable!(),
            }
            assert_eq!(f.calls(), [Call::Reply(3, Reply::Skip)], "{step} by {how}");
        }
    }
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, three()))]);
    f.feed(&[replied(3, QuestionOutcome::Skipped)]);
    let words = f.block_texts().into_iter().find_map(|(entry, body)| match body {
        BlockBody::Question { summary, .. } if entry == 3 => summary,
        _ => None,
    });
    assert_eq!(words.as_deref(), Some("Declined"));
}

/// A card scrolled away and back keeps its step, and a tab from the prompt
/// input then reaches its step tabs and the second step's first control.
#[test]
fn a_card_scrolled_away_and_back_keeps_its_step() {
    let mut f = Fixture::active();
    long_turn(&mut f);
    f.feed(&[added(22, ask(None, three()))]);
    f.press("question:22:tab:db");
    assert_eq!(f.step(22), at("db"));
    for _ in 0..3 {
        page_up(&mut f);
    }
    assert_eq!(f.step(22), at("db"), "scrolled away");
    for _ in 0..3 {
        f.cx.simulate_keystrokes("shift-pagedown");
        f.settle();
    }
    assert_eq!(f.step(22), at("db"), "and back");
    let prompt = f.prompt_handle();
    f.focus(&prompt);
    assert_eq!(f.walk(2), ["question:22:tab:db", "question:22:option:db=pg"], "the step tabs, then the second step's first control");
}

/// What a node's children are, as `Role "name"` words.
fn outline_of(read: &crate::test_support::a11y::A11yTree, node: &crate::test_support::a11y::Node) -> Vec<String> {
    read.children_of(node).iter().map(|child| format!("{} {:?}", child.role, child.name())).collect()
}

/// Decision 9, `agents-question-steps` 4.4: a stepped card's tree on its
/// second step: the group named by the message; the tab list `Questions`
/// with a tab per step (marks as descriptions, the selected one, set
/// positions); the panel named by the tab and described by the counter,
/// holding the field; then the footer in its drawn order: `Cancel`, `Back`
/// and `Next` (the stops put `Cancel` last, decision 14).
#[test]
fn a_stepped_cards_tree_on_its_second_step() {
    use crate::test_support::a11y::{self as tree, A11yTree};
    use brindle_ui::a11y::Role;
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, three()))]);
    type_name(&mut f, "Ada");
    f.press("question:3:next");
    tree::activate(f.cx);
    let read = A11yTree::read(f.cx);
    let group = read.find(Role::Group, "Which database?");
    assert_eq!(
        outline_of(&read, group),
        [r#"TabList "Questions""#, r#"TabPanel "Database""#, r#"Button "Cancel""#, r#"Button "Back""#, r#"Button "Next""#],
        "{}",
        read.outline()
    );
    let list = read.find(Role::TabList, "Questions");
    assert_eq!(list.orientation.as_deref(), Some("Horizontal"));
    let tabs = read.children_of(list);
    let summary: Vec<String> = tabs
        .iter()
        .map(|tab| format!("{} selected={:?} description={:?} set={:?}", tab.name(), tab.selected, tab.description, tab.set()))
        .collect();
    assert_eq!(
        summary,
        [
            r#"Name selected=Some(false) description=Some("answered") set=Some((1, 4))"#,
            "Database selected=Some(true) description=None set=Some((2, 4))",
            "Targets selected=Some(false) description=None set=Some((3, 4))",
            "Review selected=Some(false) description=None set=Some((4, 4))",
        ]
    );
    let panel = read.find(Role::TabPanel, "Database");
    assert_eq!(panel.description.as_deref(), Some("2 of 3"));
    assert!(read.find(Role::RadioGroup, "Database").description.is_some(), "its field is in the panel: {}", read.outline());
    assert!(read.try_find(Role::Button, "Skip").is_none(), "nothing is called Skip");
    assert!(read.find(Role::Button, "Back").offers("Click"), "Back is enabled");
}

/// `Review`'s tree: the list of row buttons named `Title: answer`, then
/// `Cancel`, `Back` and `Submit` in the drawn order.
#[test]
fn the_review_steps_tree_is_a_list_of_row_buttons_then_back_submit_and_cancel() {
    use crate::test_support::a11y::{self as tree, A11yTree};
    use brindle_ui::a11y::Role;
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, three()))]);
    type_name(&mut f, "Ada");
    f.press("question:3:review");
    tree::activate(f.cx);
    let read = A11yTree::read(f.cx);
    let group = read.find(Role::Group, "Which database?");
    assert_eq!(
        outline_of(&read, group),
        [r#"TabList "Questions""#, r#"TabPanel "Review""#, r#"Button "Cancel""#, r#"Button "Back""#, r#"Button "Submit""#],
        "{}",
        read.outline()
    );
    let panel = read.find(Role::TabPanel, "Review");
    let list = read.children_of(panel).into_iter().find(|node| node.is(Role::List)).unwrap_or_else(|| panic!("a list: {}", read.outline()));
    let items = read.children_of(list);
    assert_eq!(items.len(), 3);
    let rows: Vec<(String, Option<(u64, u64)>)> = items
        .iter()
        .map(|item| {
            let button = read.children_of(item).into_iter().find(|node| node.is(Role::Button)).unwrap_or_else(|| panic!("a button: {}", read.outline()));
            (button.name().to_string(), item.set())
        })
        .collect();
    assert_eq!(
        rows,
        [("Name: Ada".into(), Some((1, 3))), ("Database: Required".into(), Some((2, 3))), ("Targets: No answer".into(), Some((3, 3)))]
    );
}

/// A one-field card's tree: the group, its field, `Submit` and `Cancel`,
/// with no tab list or tab panel and no `Skip`.
#[test]
fn a_one_field_cards_tree_has_no_tab_list_or_panel() {
    use crate::test_support::a11y::{self as tree, A11yTree};
    use brindle_ui::a11y::Role;
    let mut f = Fixture::active();
    f.feed(&[ready(), added(1, user("hi")), working(), said(), added(3, ask(None, vec![name()]))]);
    tree::activate(f.cx);
    let read = A11yTree::read(f.cx);
    assert!(read.with_role(Role::TabList).is_empty() && read.with_role(Role::TabPanel).is_empty(), "{}", read.outline());
    let group = read.find(Role::Group, "Which database?");
    let outline = outline_of(&read, group);
    let buttons: Vec<&str> = outline.iter().map(String::as_str).filter(|node| node.starts_with("Button")).collect();
    assert_eq!(buttons, [r#"Button "Cancel""#, r#"Button "Submit""#], "drawn order: {outline:?}");
    assert!(outline.iter().any(|node| node.contains("Name")), "{outline:?}");
    assert!(read.try_find(Role::Button, "Skip").is_none() && read.try_find(Role::Button, "Next").is_none());
}
