//! Pins client protocol 4's transcript event forms (design decision 6):
//! every event kind and every value of the closed enums inside an event,
//! each in a fixture of `tests/fixtures/v4/`.
//!
//! - `fixtures_decode_to_their_events` reads each fixture and compares it
//!   with its event below.
//! - `encoding_the_events_reproduces_the_fixtures` encodes each event and
//!   compares it with its fixture, byte for byte, in the fixtures' form:
//!   compact JSON with every object's keys sorted, so the bytes don't depend
//!   on whether a build turns on serde_json's `preserve_order`.
//! - `every_form_appears_in_a_fixture` checks that every variant of the
//!   event's enums is in some fixture.
//! - `an_unknown_field_anywhere_is_ignored`,
//!   `an_unknown_kind_or_value_is_a_decode_error`: the rules a protocol 4
//!   client relies on.
//!
//! A fixture is frozen once it has shipped (process R5): a new form gets a
//! new fixture, and the old ones keep passing byte for byte.
//! `BRINDLE_REGEN_FIXTURES=1 cargo test -p brindle-transcript --test events`
//! writes only fixtures that don't exist yet; it never rewrites one. To
//! rework a fixture that never shipped, delete it and regenerate.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Once;

use brindle_transcript::{
    AgentState, Asked, AskedCommand, AskedDir, AskedRun, StartStage, Attachment, Citation, OptionDefault, AttachmentId, ImageType, ContextUsage, Continuation, Conversation, DiffLine, Entry, EntryId, Event, Exit, FileChange,
    FileOp, HoldReason, Hunk, Location, LoginKind, LoginMethod, NoticeLevel, NoticeWeight, OptionCategory,
    ItemStatus, OptionChoice, OptionControl, Output, PermissionKind, PermissionOption,
    PermissionOutcome, Plan, PlanBody, PlanItem, Priority, SendingHow, SessionOption, SlashCommand, Slot, StopReason, ToolItem, ToolKind, ToolStatus, TurnState,
};
use brindle_transcript::{AccountKind, Billing, Cost, Login, SessionDetails, SpentCost};
use brindle_transcript::{
    Amounts, LimitHit, MeterStatus, Nano, PoolState, QuotaMeter, QuotaPool, QuotaSnapshot, QuotaSource, Share, Unit,
    WindowLength,
};
use brindle_transcript::{
    ChoiceEfforts, CompactionFacts, CompactionStatus, CompactionTrigger, Failure, FailureAction,
    FailureCategory, ModeKind, Severity, SkillMark, ToolHint,
};
use brindle_transcript::{ListPage, MessagePhase, MoreChoices, SetsOption};
use brindle_transcript::{
    Choice, Field, FieldKind, Form, FormValue, OtherAnswer, QuestionOutcome, TextFormat,
};
use brindle_transcript::AgentTurn;
use brindle_transcript::{AllowedParts, ByHand, RemoteControl, RemoteLink, RuleDecision, RuleList, RuleRef, RuledBy, RulesState};
use brindle_transcript::{Point, PointUse};
use brindle_transcript::{
    Ask, BackgroundTask, Child, ChildEnd, ChildState, Goal, GoalAction, GoalStatus, TaskKind, TaskState, ThreadId,
};
use brindle_transcript::{
    NotKept, NotShown, Original, Picture, SentCopy, SentFile, SentFiles, SentId, SentPath, SentState, StoreName,
};
use serde_json::{Map, Value, json};

/// A JSON object's map, for a conversation's details.
fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            panic!("not an object: {value}")
        }
    }
}

/// Declares an enum's forms: a function naming the form of a value, from a
/// match over every variant with no `_ =>` arm (railway R3), and the list
/// of every name. A new variant fails to compile here until it is named,
/// and once named it must appear in a fixture.
macro_rules! forms {
    ($name:ident, $all:ident, $ty:ty, $prefix:literal: $($variant:ident),+ $(,)?) => {
        fn $name(value: &$ty) -> &'static str {
            type Enum = $ty;
            match value {
                $(Enum::$variant { .. } => concat!($prefix, stringify!($variant)),)+
            }
        }
        const $all: &[&str] = &[$(concat!($prefix, stringify!($variant))),+];
    };
}

forms!(event_form, EVENT_FORMS, Event, "Event::":
    Added, Appended, ToolChanged, ToolItems, ToolOutput, Answered, Queue, Turn, Agent,
    Conversation, Trimmed, Window, Commands, Options, Plan, PlanAppended, PlanRemoved, Cited, Revised,
    Compacted, Suggested, Cleared, Replied, AgentTurn, Pointed, Rewound, Child, Asked, AskSettled, Cut, SentLooked, Task, TaskRemoved, Goal,
    RemoteControl, Rules);
forms!(ruled_by_form, RULED_BY_FORMS, RuledBy, "RuledBy::": One, Parts);
forms!(rule_list_form, RULE_LIST_FORMS, RuleList, "RuleList::": Global, Profile);
forms!(rule_decision_form, RULE_DECISION_FORMS, RuleDecision, "RuleDecision::": Allow, Deny);
forms!(by_hand_form, BY_HAND_FORMS, ByHand, "ByHand::":
    Unread, AskedAgain, TooLarge, MoreThanOne, UnknownField, Paths, Plan, OwnFiles, Options, NothingToSuggest, Unknown);
forms!(remote_control_form, REMOTE_CONTROL_FORMS, RemoteControl, "RemoteControl::": Off, On, Changing);
forms!(sent_files_form, SENT_FILES_FORMS, SentFiles, "SentFiles::": Looking, Looked);
forms!(sent_state_form, SENT_STATE_FORMS, SentState, "SentState::": There, NotShown);
forms!(not_shown_form, NOT_SHOWN_FORMS, NotShown, "NotShown::": Missing, NotAFile, Unreadable, Network, TooSlow, Hidden);
forms!(sent_copy_form, SENT_COPY_FORMS, SentCopy, "SentCopy::": Kept, NotKept);
forms!(not_kept_form, NOT_KEPT_FORMS, NotKept, "NotKept::": TooLarge, NoRoom, TooSlow, Failed, Gone);
forms!(child_state_form, CHILD_STATE_FORMS, ChildState, "ChildState::": Running, Blocked, Ended);
forms!(child_end_form, CHILD_END_FORMS, ChildEnd, "ChildEnd::":
    Completed, Failed, Cancelled, Disconnected, Other);
forms!(task_kind_form, TASK_KIND_FORMS, TaskKind, "TaskKind::": Shell, Workflow, Monitor, Task, Turn, Other);
forms!(task_state_form, TASK_STATE_FORMS, TaskState, "TaskState::":
    Running, Paused, Completed, Failed, Stopped, Lost);
forms!(goal_status_form, GOAL_STATUS_FORMS, GoalStatus, "GoalStatus::":
    Active, Paused, Blocked, Limited, Complete);
forms!(goal_action_form, GOAL_ACTION_FORMS, GoalAction, "GoalAction::": Pause, Resume, Clear);
forms!(point_use_form, POINT_USE_FORMS, PointUse, "PointUse::": Fork, Rewind, ForkAndRewind);
forms!(agent_turn_form, AGENT_TURN_FORMS, AgentTurn, "AgentTurn::": Idle, Running, Stopping);
forms!(field_kind_form, FIELD_KIND_FORMS, FieldKind, "FieldKind::":
    Text, Number, Integer, Boolean, Single, Multi);
forms!(text_format_form, TEXT_FORMAT_FORMS, TextFormat, "TextFormat::": Email, Uri, Date, DateTime);
forms!(form_value_form, FORM_VALUE_FORMS, FormValue, "FormValue::": Text, Number, Integer, Boolean, Many, Hidden);
forms!(question_outcome_form, QUESTION_OUTCOME_FORMS, QuestionOutcome, "QuestionOutcome::":
    Answered, Skipped, Cancelled, Withdrawn);
forms!(message_phase_form, MESSAGE_PHASE_FORMS, MessagePhase, "MessagePhase::": Commentary, FinalAnswer);
forms!(failure_category_form, FAILURE_CATEGORY_FORMS, FailureCategory, "FailureCategory::":
    Service, Limit, Request, Connection, Unknown);
forms!(severity_form, SEVERITY_FORMS, Severity, "Severity::": Warning, Error);
forms!(failure_action_form, FAILURE_ACTION_FORMS, FailureAction, "FailureAction::":
    Retry, Login, NewSession);
forms!(compaction_status_form, COMPACTION_STATUS_FORMS, CompactionStatus, "CompactionStatus::":
    InProgress, Completed, Failed, Cancelled, Other);
forms!(compaction_trigger_form, COMPACTION_TRIGGER_FORMS, CompactionTrigger, "CompactionTrigger::":
    Manual, Automatic, Idle, Other);
forms!(tool_hint_form, TOOL_HINT_FORMS, ToolHint, "ToolHint::": Command, Mcp, Skill, Subagent, Message);
forms!(mode_kind_form, MODE_KIND_FORMS, ModeKind, "ModeKind::": Standard, Plan, AutoReview, FullAccess);
forms!(plan_body_form, PLAN_BODY_FORMS, PlanBody, "PlanBody::": Items, Markdown);
forms!(item_status_form, ITEM_STATUS_FORMS, ItemStatus, "ItemStatus::":
    Pending, InProgress, Completed, Cancelled, Other);
forms!(priority_form, PRIORITY_FORMS, Priority, "Priority::": High, Medium, Low, Other);
forms!(category_form, CATEGORY_FORMS, OptionCategory, "OptionCategory::":
    Mode, Model, ModelConfig, ThoughtLevel, Other);
forms!(control_form, CONTROL_FORMS, OptionControl, "OptionControl::": Select, Toggle);
forms!(tool_item_form, TOOL_ITEM_FORMS, ToolItem, "ToolItem::": Text, Diff, Output);
forms!(file_op_form, FILE_OP_FORMS, FileOp, "FileOp::": Add, Delete, Modify, Move, Copy, Other);
forms!(diff_line_form, DIFF_LINE_FORMS, DiffLine, "DiffLine::": Context, Added, Removed);
forms!(exit_form, EXIT_FORMS, Exit, "Exit::": Code, Signal);
forms!(entry_form, ENTRY_FORMS, Entry, "Entry::":
    User, Agent, Thought, Relayed, Tool, Permission, Question, Notice, Failure, Compaction, Sent, Subagent,
    SubagentMessage);
forms!(tool_kind_form, TOOL_KIND_FORMS, ToolKind, "ToolKind::":
    Read, Edit, Delete, Move, Search, Execute, Think, Fetch, SwitchMode, Other);
forms!(tool_status_form, TOOL_STATUS_FORMS, ToolStatus, "ToolStatus::":
    Pending, InProgress, Completed, Failed);
forms!(notice_level_form, NOTICE_LEVEL_FORMS, NoticeLevel, "NoticeLevel::": Info, Warning, Error);
forms!(notice_weight_form, NOTICE_WEIGHT_FORMS, NoticeWeight, "NoticeWeight::": Normal, Detail);
forms!(permission_kind_form, PERMISSION_KIND_FORMS, PermissionKind, "PermissionKind::":
    AllowOnce, AllowAlways, RejectOnce, RejectAlways);
forms!(outcome_form, OUTCOME_FORMS, PermissionOutcome, "PermissionOutcome::": Selected, Cancelled, AllowedByBrindle, Ruled);
forms!(asked_run_form, ASKED_RUN_FORMS, AskedRun, "AskedRun::": Command, Unread, Missing, Garbled);
forms!(slot_form, SLOT_FORMS, Slot, "Slot::": Empty, Waiting, Held, Sending);
forms!(sending_form, SENDING_FORMS, SendingHow, "SendingHow::": Steering, Stopping);
forms!(hold_form, HOLD_FORMS, HoldReason, "HoldReason::":
    Cancelled, Failed, Stopped, LoginRequired, AgentStopped, OutputLost, Unconfirmed);
forms!(turn_form, TURN_FORMS, TurnState, "TurnState::":
    Idle, Working, Blocked, Cancelling, Ended, Failed);
forms!(stop_form, STOP_FORMS, StopReason, "StopReason::":
    EndTurn, MaxTokens, MaxTurnRequests, Refusal, Cancelled, Other);
forms!(agent_form, AGENT_FORMS, AgentState, "AgentState::":
    Starting, Ready, LoginRequired, LoggingIn, Failed, Exited, Lost, Choosing);
forms!(start_stage_form, START_STAGE_FORMS, StartStage, "StartStage::":
    Launching, Opening, Continuing, Applying);
forms!(continuation_form, CONTINUATION_FORMS, Continuation, "Continuation::":
    ResumeAndLoad, Resume, Load, Neither);
forms!(login_kind_form, LOGIN_KIND_FORMS, LoginKind, "LoginKind::": Agent, Terminal);
forms!(attachment_form, ATTACHMENT_FORMS, Attachment, "Attachment::": Link, Text, Image);
forms!(image_type_form, IMAGE_TYPE_FORMS, ImageType, "ImageType::": Png, Jpeg, Gif, Webp);

/// An attachment's form and, for an image, its type's.
fn attachment_forms(attachment: &Attachment) -> Vec<&'static str> {
    let mut forms = vec![attachment_form(attachment)];
    if let Attachment::Image { kind, .. } = attachment {
        forms.push(image_type_form(kind));
    }
    forms
}

fn expected_forms() -> Vec<&'static str> {
    [
        EVENT_FORMS,
        ENTRY_FORMS,
        TOOL_KIND_FORMS,
        TOOL_STATUS_FORMS,
        NOTICE_LEVEL_FORMS,
        NOTICE_WEIGHT_FORMS,
        PERMISSION_KIND_FORMS,
        OUTCOME_FORMS,
        ASKED_RUN_FORMS,
        SLOT_FORMS,
        SENDING_FORMS,
        HOLD_FORMS,
        TURN_FORMS,
        AGENT_TURN_FORMS,
        STOP_FORMS,
        AGENT_FORMS,
        START_STAGE_FORMS,
        CONTINUATION_FORMS,
        LOGIN_KIND_FORMS,
        TOOL_ITEM_FORMS,
        FILE_OP_FORMS,
        DIFF_LINE_FORMS,
        EXIT_FORMS,
        CATEGORY_FORMS,
        CONTROL_FORMS,
        ATTACHMENT_FORMS,
        IMAGE_TYPE_FORMS,
        PLAN_BODY_FORMS,
        ITEM_STATUS_FORMS,
        PRIORITY_FORMS,
        FAILURE_CATEGORY_FORMS,
        SEVERITY_FORMS,
        FAILURE_ACTION_FORMS,
        COMPACTION_STATUS_FORMS,
        COMPACTION_TRIGGER_FORMS,
        TOOL_HINT_FORMS,
        MODE_KIND_FORMS,
        MESSAGE_PHASE_FORMS,
        FIELD_KIND_FORMS,
        TEXT_FORMAT_FORMS,
        FORM_VALUE_FORMS,
        QUESTION_OUTCOME_FORMS,
        POINT_USE_FORMS,
        CHILD_STATE_FORMS,
        CHILD_END_FORMS,
        TASK_KIND_FORMS,
        TASK_STATE_FORMS,
        GOAL_STATUS_FORMS,
        GOAL_ACTION_FORMS,
        REMOTE_CONTROL_FORMS,
        RULED_BY_FORMS,
        RULE_LIST_FORMS,
        RULE_DECISION_FORMS,
        BY_HAND_FORMS,
        SENT_FILES_FORMS,
        SENT_STATE_FORMS,
        NOT_SHOWN_FORMS,
        SENT_COPY_FORMS,
        NOT_KEPT_FORMS,
    ]
    .concat()
}

/// Looked-at files' forms: each one's state, and why it isn't shown.
fn sent_file_forms(files: &[SentFile], forms: &mut Vec<&'static str>) {
    for file in files {
        forms.push(sent_state_form(&file.state));
        match &file.state {
            SentState::NotShown { why } => forms.push(not_shown_form(why)),
            SentState::There { copy, .. } => {
                forms.push(sent_copy_form(copy));
                match copy {
                    SentCopy::NotKept { why } => forms.push(not_kept_form(why)),
                    SentCopy::Kept { picture, .. } => {
                        forms.extend(picture.iter().map(|picture| image_type_form(&picture.kind())));
                    }
                }
            }
        }
    }
}

/// A question outcome's forms: its own and its values'.
fn question_outcome_forms(outcome: &QuestionOutcome, forms: &mut Vec<&'static str>) {
    forms.push(question_outcome_form(outcome));
    if let QuestionOutcome::Answered { values } = outcome {
        forms.extend(values.values().map(form_value_form));
    }
}

/// A form's forms: each field's kind and a text field's format.
fn form_forms(form: &Form, forms: &mut Vec<&'static str>) {
    for field in &form.fields {
        forms.push(field_kind_form(&field.kind));
        if let FieldKind::Text { format: Some(format), .. } = &field.kind {
            forms.push(text_format_form(format));
        }
    }
}

/// A failure's forms: its category, severity and actions.
fn failure_forms(failure: &Failure, forms: &mut Vec<&'static str>) {
    forms.push(failure_category_form(&failure.category));
    forms.push(severity_form(&failure.severity));
    forms.extend(failure.actions.iter().map(failure_action_form));
}

/// A compaction's forms: its status and its trigger, when it has one.
fn compaction_forms(status: &CompactionStatus, facts: &CompactionFacts, forms: &mut Vec<&'static str>) {
    forms.push(compaction_status_form(status));
    forms.extend(facts.trigger.iter().map(compaction_trigger_form));
}

fn item_forms(item: &ToolItem, forms: &mut Vec<&'static str>) {
    forms.push(tool_item_form(item));
    match item {
        ToolItem::Diff(change) => {
            forms.push(file_op_form(&change.op));
            forms.extend(
                change
                    .hunks
                    .iter()
                    .flat_map(|hunk| &hunk.lines)
                    .map(diff_line_form),
            );
        }
        ToolItem::Output(output) => forms.extend(output.exit.iter().map(exit_form)),
        ToolItem::Text { .. } => {}
    }
}

fn stop_forms(stop: &StopReason, forms: &mut Vec<&'static str>) {
    forms.push(stop_form(stop));
}

fn entry_forms(entry: &Entry, forms: &mut Vec<&'static str>) {
    forms.push(entry_form(entry));
    match entry {
        Entry::Tool {
            kind,
            status,
            content,
            hint,
            ..
        } => {
            forms.push(tool_kind_form(kind));
            forms.push(tool_status_form(status));
            for item in content {
                item_forms(item, forms);
            }
            forms.extend(hint.iter().map(tool_hint_form));
        }
        Entry::Failure(failure) => failure_forms(failure, forms),
        Entry::Compaction { status, facts, .. } => compaction_forms(status, facts, forms),
        Entry::Permission {
            options, outcome, asks, ..
        } => {
            forms.extend(asks.iter().filter_map(|asks| asks.run.as_ref()).map(asked_run_form));
            forms.extend(asks.iter().filter_map(|asks| asks.by_hand.as_ref()).map(by_hand_form));
            forms.extend(
                options
                    .iter()
                    .map(|option| permission_kind_form(&option.kind)),
            );
            forms.extend(outcome.iter().map(outcome_form));
        }
        Entry::Question { form, outcome, .. } => {
            form_forms(form, forms);
            if let Some(outcome) = outcome {
                question_outcome_forms(outcome, forms);
            }
        }
        Entry::Notice { level, weight, .. } => {
            forms.push(notice_level_form(level));
            forms.push(notice_weight_form(weight));
        }
        Entry::User { attachments, point, .. } => {
            forms.extend(attachments.iter().flat_map(attachment_forms));
            forms.extend(point.iter().map(|point| point_use_form(&point.uses)));
        }
        Entry::Agent { phase, .. } => forms.extend(phase.iter().map(message_phase_form)),
        Entry::Sent { files, .. } => {
            forms.push(sent_files_form(files));
            if let SentFiles::Looked { files } = files {
                sent_file_forms(files, forms);
            }
        }
        Entry::Thought { .. } | Entry::Relayed { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. } => {}
    }
}

/// The event's form and the forms of every enum value inside it.
fn forms(event: &Event) -> Vec<&'static str> {
    let mut forms = vec![event_form(event)];
    match event {
        Event::Added { entry, .. } => entry_forms(entry, &mut forms),
        Event::ToolChanged { kind, status, hint, .. } => {
            forms.extend(kind.iter().map(tool_kind_form));
            forms.extend(status.iter().map(tool_status_form));
            forms.extend(hint.iter().map(tool_hint_form));
        }
        Event::Revised { failure, .. } => failure_forms(failure, &mut forms),
        Event::Compacted { status, facts, .. } => compaction_forms(status, facts, &mut forms),
        Event::ToolItems { items, .. } => {
            for item in items {
                item_forms(item, &mut forms);
            }
        }
        Event::ToolOutput { exit, .. } => forms.extend(exit.iter().map(exit_form)),
        Event::Answered { outcome, .. } => {
            forms.push(outcome_form(outcome));
            if let PermissionOutcome::Ruled { by, .. } = outcome {
                forms.push(ruled_by_form(by));
                forms.extend(by.rules().iter().flat_map(|rule| [rule_list_form(&rule.list), rule_decision_form(&rule.decision)]));
            }
        }
        Event::Pointed { point, .. } => forms.extend(point.iter().map(|point| point_use_form(&point.uses))),
        Event::Replied { outcome, .. } => question_outcome_forms(outcome, &mut forms),
        Event::Queue { slot } => {
            forms.push(slot_form(slot));
            forms.extend(slot.attachments().iter().flat_map(attachment_forms));
            if let Slot::Held { reason, .. } = slot {
                forms.push(hold_form(reason));
                if let HoldReason::Stopped { stop } = reason {
                    stop_forms(stop, &mut forms);
                }
            }
            if let Slot::Sending { how, .. } = slot {
                forms.push(sending_form(how));
            }
        }
        Event::Turn { state } => {
            forms.push(turn_form(state));
            if let TurnState::Ended { stop } = state {
                stop_forms(stop, &mut forms);
            }
        }
        Event::AgentTurn { state } => forms.push(agent_turn_form(state)),
        Event::Agent { state } => {
            forms.push(agent_form(state));
            if let AgentState::LoginRequired { methods, .. } = state {
                forms.extend(methods.iter().map(|method| login_kind_form(&method.kind)));
            }
            if let AgentState::Starting { stage } = state {
                forms.push(start_stage_form(stage));
            }
        }
        Event::Conversation { conversation } => {
            forms.push(continuation_form(&conversation.continuation));
        }
        Event::Options { options, .. } => {
            for option in options {
                forms.push(category_form(&option.category));
                forms.push(control_form(&option.kind));
                if let OptionControl::Select { choices, .. } = &option.kind {
                    forms.extend(choices.iter().filter_map(|choice| choice.mode.as_ref()).map(mode_kind_form));
                }
            }
        }
        Event::Plan { plan } => {
            forms.push(plan_body_form(&plan.body));
            if let PlanBody::Items { items, .. } = &plan.body {
                for item in items {
                    forms.push(item_status_form(&item.status));
                    forms.push(priority_form(&item.priority));
                }
            }
        }
        Event::Child { child } => {
            forms.push(child_state_form(&child.state));
            if let ChildState::Ended { end } = &child.state {
                forms.push(child_end_form(end));
            }
        }
        Event::Asked(ask) => {
            entry_forms(&ask.request, &mut forms);
            if let Some(call) = &ask.call {
                entry_forms(call, &mut forms);
            }
        }
        Event::Cut { entry, .. } => entry_forms(entry, &mut forms),
        Event::SentLooked { files, .. } => sent_file_forms(files, &mut forms),
        Event::Task { task } => {
            forms.push(task_kind_form(&task.kind));
            forms.push(task_state_form(&task.state));
        }
        Event::Goal { goal } => {
            if let Some(goal) = goal {
                forms.push(goal_status_form(&goal.status));
                forms.extend(goal.actions.iter().map(goal_action_form));
            }
        }
        Event::RemoteControl { state } => forms.extend(state.as_ref().map(remote_control_form)),
        Event::Rules { state } => forms.extend(state.iter().flat_map(|state| &state.broken).map(rule_list_form)),
        Event::Appended { .. }
        | Event::AskSettled { .. }
        | Event::TaskRemoved { .. }
        | Event::Trimmed { .. }
        | Event::Cleared { .. }
        | Event::Rewound { .. }
        | Event::Window { .. }
        | Event::Commands { .. }
        | Event::PlanAppended { .. }
        | Event::PlanRemoved { .. }
        | Event::Cited { .. }
        | Event::Suggested { .. } => {}
    }
    forms
}

// The fixtures.

fn id(n: u64) -> EntryId {
    EntryId(n)
}

fn added(n: u64, entry: Entry) -> Event {
    Event::Added { id: id(n), entry }
}

fn tool_changed(kind: ToolKind, status: ToolStatus) -> Event {
    changed(None, Some(kind), Some(status))
}

/// A `ToolChanged` of entry 4's title, kind and status alone.
fn changed(title: Option<&str>, kind: Option<ToolKind>, status: Option<ToolStatus>) -> Event {
    Event::ToolChanged {
        id: id(4),
        title: title.map(Into::into),
        kind,
        status,
        locations: None,
        input: None,
        result: None,
        more: None,
        hint: None,
        backgrounded: false,
    }
}

/// A `ToolChanged` of entry 4's content fields alone.
fn changed_content(
    locations: Option<Vec<Location>>,
    input: Option<Option<String>>,
    result: Option<Option<String>>,
    more: Option<u32>,
) -> Event {
    Event::ToolChanged {
        id: id(4),
        title: None,
        kind: None,
        status: None,
        locations,
        input,
        result,
        more,
        hint: None,
        backgrounded: false,
    }
}

fn text_item(text: &str) -> ToolItem {
    ToolItem::Text {
        text: text.into(),
        cut: false,
    }
}

fn change(op: FileOp, path: &str, hunks: Vec<Hunk>, omitted: u32) -> ToolItem {
    ToolItem::Diff(FileChange {
        op,
        path: path.into(),
        hunks,
        omitted,
    })
}

fn tool_items(from: u32, items: Vec<ToolItem>) -> Event {
    Event::ToolItems {
        id: id(4),
        from,
        items,
    }
}

fn held(reason: HoldReason) -> Event {
    Event::Queue {
        slot: Slot::held("and then the tests", reason),
    }
}

/// A message to subagent 1 that no call says it sent.
fn messaged(task: Option<&str>) -> Entry {
    Entry::SubagentMessage {
        thread: ThreadId(1),
        task: task.map(Into::into),
    }
}

/// A sent file that is there, one with neither a real path nor a time, and
/// one for each reason a file can't be shown.
fn sent_files() -> Vec<SentFile> {
    // As before copies were kept.
    let there = |path: &str, original: Original| {
        SentFile::new(SentPath::new(path), SentState::There { original, copy: SentCopy::default() })
    };
    let mut files = vec![
        there(
            "~/out/chart.png",
            Original {
                path: Some("/home/u/out/chart.png".into()),
                bytes: 2048,
                modified: Some(1_766_448_000_123_456_789),
            },
        ),
        there("/p/a.png", Original { path: None, bytes: 0, modified: None }),
    ];
    files.extend(NotShown::ALL.map(|why| SentFile::new(SentPath::new("/p/gone.png"), SentState::NotShown { why })));
    files
}

/// A sent file of each type of image and one that is none, each with a copy,
/// and one for each reason that there is no copy (`agents-sent-files`).
fn copied_files() -> Vec<SentFile> {
    let store = StoreName::new("20261222-00ab34cd56ef7890").expect("a store's name");
    let there = |name: &str, copy: SentCopy| {
        let original = Original { path: None, bytes: 2048, modified: None };
        SentFile::new(SentPath::new(&format!("/p/{name}")), SentState::There { original, copy })
    };
    let mut files: Vec<SentFile> = ImageType::ALL
        .into_iter()
        .zip(7u64..)
        .map(|(kind, id)| {
            let picture = Picture::new(kind, 640, 480);
            there(&format!("a.{}", kind.name()), SentCopy::Kept { store: store.clone(), id: SentId(id), picture })
        })
        .collect();
    files.push(there("report.pdf", SentCopy::Kept { store, id: SentId(11), picture: None }));
    files.extend(NotKept::ALL.map(|why| there("big.bin", SentCopy::NotKept { why })));
    files
}

/// An image of each type, then a kept text.
fn images() -> Vec<Attachment> {
    let mut images: Vec<Attachment> = ImageType::ALL
        .into_iter()
        .zip(1u64..)
        .map(|(kind, id)| Attachment::Image {
            id: AttachmentId(id),
            name: format!("shot.{}", kind.name()),
            kind,
            bytes: 204_800 * id,
            at: None,
        })
        .collect();
    images.push(Attachment::Text {
        id: AttachmentId(5),
        name: "build log".into(),
        bytes: 3 * 1024 * 1024,
        at: None,
    });
    images
}

/// `look at  and fix it` and its attachments: a pasted text placed at byte
/// 8, and one of each other kind, the link placed at the text's end.
fn placed() -> (String, Vec<Attachment>) {
    let text = "look at  and fix it".to_string();
    let end = text.len() as u64;
    let attachments = vec![
        Attachment::Text {
            id: AttachmentId(1),
            name: "pasted text".into(),
            bytes: 21_504,
            at: Some(8),
        },
        Attachment::Link {
            path: "src/main.rs".into(),
            name: "main.rs".into(),
            at: Some(end),
        },
        Attachment::Image {
            id: AttachmentId(2),
            name: "shot.png".into(),
            kind: ImageType::Png,
            bytes: 204_800,
            at: None,
        },
    ];
    (text, attachments)
}

/// A kept text and a link, in that order.
fn attachments() -> Vec<Attachment> {
    vec![
        Attachment::Text {
            id: AttachmentId(1),
            name: "cargo test".into(),
            bytes: 262_144,
            at: None,
        },
        Attachment::Link {
            path: "src/main.rs".into(),
            name: "main.rs".into(),
            at: None,
        },
    ]
}

fn turn(state: TurnState) -> Event {
    Event::Turn { state }
}

fn ended(stop: StopReason) -> Event {
    turn(TurnState::Ended { stop })
}

fn agent(state: AgentState) -> Event {
    Event::Agent { state }
}

fn option(id: &str, name: &str, kind: PermissionKind) -> PermissionOption {
    PermissionOption {
        id: id.into(),
        name: name.into(),
        kind,
        cut: false,
    }
}

/// A permission request that asked `asks`.
fn asking(asks: Asked) -> Event {
    added(
        5,
        Entry::Permission {
            call: Some("call_1".into()),
            title: "Run command?".into(),
            description: None,
            asks: Some(asks),
            options: vec![PermissionOption {
                id: "allow-once".into(),
                name: "Allow".into(),
                kind: PermissionKind::AllowOnce,
                cut: false,
            }],
            outcome: None,
        },
    )
}

/// A permission request that no rule may allow, and why.
fn by_hand(why: ByHand) -> Event {
    asking(Asked { by_hand: Some(why), ..Default::default() })
}

/// A rule's answer.
fn ruled(option: &str, list: RuleList, number: u32, name: Option<&str>, decision: RuleDecision) -> Event {
    let rule = RuleRef { list, number, name: name.map(str::to_owned), decision };
    Event::Answered { id: id(7), outcome: PermissionOutcome::Ruled { option: option.into(), by: RuledBy::One(rule) } }
}

/// The answer of several rules, each of which allowed a part of a command.
fn ruled_by_parts(rules: Vec<RuleRef>) -> Event {
    let by = RuledBy::Parts(AllowedParts::new(rules).expect("rules that allow"));
    Event::Answered { id: id(7), outcome: PermissionOutcome::Ruled { option: "allow_once".into(), by } }
}

/// Every fixture: its name and its event.
fn fixtures() -> Vec<(&'static str, Event)> {
    vec![
        (
            "added-user",
            added(
                1,
                Entry::user("Write notes.md\nwith a \"title\"\tand é"),
            ),
        ),
        ("added-agent", added(2, Entry::agent("Hel"))),
        (
            "appended",
            Event::Appended {
                id: id(2),
                text: "lo!".into(),
            },
        ),
        // OpenSpec change `agents-ui-reference-gaps`: protocol 4, amended.
        (
            "added-relayed",
            added(
                3,
                Entry::Relayed {
                    text: "[Request interrupted by user for tool use]".into(),
                },
            ),
        ),
        (
            "cited",
            Event::Cited {
                id: id(2),
                citation: Citation {
                    at: 5,
                    uri: "https://docs.rs/serde".into(),
                    name: "serde".into(),
                    title: Some("serde - Rust".into()),
                    description: Some("A serialization framework".into()),
                },
            },
        ),
        (
            "added-agent-citations",
            added(
                2,
                Entry::Agent {
                    text: "See the docs.".into(),
                    citations: vec![Citation {
                        at: 13,
                        uri: "file:///home/me/notes.md".into(),
                        name: "notes.md".into(),
                        title: None,
                        description: None,
                    }],
                    phase: None,
                },
            ),
        ),
        (
            "added-agent-phase",
            Event::Added {
                id: id(2),
                entry: Entry::agent_in("I'll run the tests.", Some(MessagePhase::Commentary)),
            },
        ),
        (
            "added-agent-phase-final",
            Event::Added {
                id: id(3),
                entry: Entry::agent_in("The tests pass.", Some(MessagePhase::FinalAnswer)),
            },
        ),
        (
            "added-thought",
            added(
                3,
                Entry::Thought {
                    text: "The user wants a file.".into(),
                },
            ),
        ),
        (
            "added-tool",
            added(
                4,
                Entry::tool(
                    "call_1".into(),
                    "Write notes.md".into(),
                    ToolKind::Edit,
                    ToolStatus::Pending,
                ),
            ),
        ),
        (
            "added-permission",
            added(
                5,
                Entry::Permission {
                    call: Some("call_1".into()),
                    title: "Write notes.md".into(),
                    description: None,
                    asks: None,
                    options: vec![
                        option("allow-once", "Allow", PermissionKind::AllowOnce),
                        option("allow-always", "Always allow", PermissionKind::AllowAlways),
                        option("reject-once", "Reject", PermissionKind::RejectOnce),
                        option(
                            "reject-always",
                            "Always reject",
                            PermissionKind::RejectAlways,
                        ),
                    ],
                    outcome: None,
                },
            ),
        ),
        (
            "added-permission-answered",
            added(
                6,
                Entry::Permission {
                    call: None,
                    title: "Run make".into(),
                    description: None,
                    asks: None,
                    options: vec![option("allow-once", "Allow", PermissionKind::AllowOnce)],
                    outcome: Some(PermissionOutcome::Selected {
                        option: "allow-once".into(),
                    }),
                },
            ),
        ),
        (
            "added-notice-info",
            added(
                7,
                Entry::Notice {
                    level: NoticeLevel::Info,
                    weight: NoticeWeight::Normal,
                    text: "2 lines were not ACP messages".into(),
                },
            ),
        ),
        (
            "added-notice-warning",
            added(
                8,
                Entry::Notice {
                    level: NoticeLevel::Warning,
                    weight: NoticeWeight::Normal,
                    text: "output was lost while the terminal server restarted".into(),
                },
            ),
        ),
        (
            "added-notice-error",
            added(
                9,
                Entry::Notice {
                    level: NoticeLevel::Error,
                    weight: NoticeWeight::Normal,
                    text: "fatal: no model".into(),
                },
            ),
        ),
        (
            "added-notice-detail",
            added(
                10,
                Entry::Notice {
                    level: NoticeLevel::Warning,
                    weight: NoticeWeight::Detail,
                    text: "the agent offered 112 commands; 100 are kept".into(),
                },
            ),
        ),
        (
            "tool-changed",
            changed(
                Some("Write notes.md (3 lines)"),
                Some(ToolKind::Edit),
                Some(ToolStatus::InProgress),
            ),
        ),
        ("tool-changed-nothing", changed(None, None, None)),
        (
            "tool-changed-read",
            tool_changed(ToolKind::Read, ToolStatus::Pending),
        ),
        (
            "tool-changed-delete",
            tool_changed(ToolKind::Delete, ToolStatus::InProgress),
        ),
        (
            "tool-changed-move",
            tool_changed(ToolKind::Move, ToolStatus::Completed),
        ),
        (
            "tool-changed-search",
            tool_changed(ToolKind::Search, ToolStatus::Failed),
        ),
        (
            "tool-changed-execute",
            tool_changed(ToolKind::Execute, ToolStatus::Pending),
        ),
        (
            "tool-changed-think",
            tool_changed(ToolKind::Think, ToolStatus::InProgress),
        ),
        (
            "tool-changed-fetch",
            tool_changed(ToolKind::Fetch, ToolStatus::Completed),
        ),
        (
            "tool-changed-switch-mode",
            tool_changed(ToolKind::SwitchMode, ToolStatus::Failed),
        ),
        (
            "tool-changed-other",
            tool_changed(ToolKind::Other, ToolStatus::Completed),
        ),
        (
            "answered-selected",
            Event::Answered {
                id: id(5),
                outcome: PermissionOutcome::Selected {
                    option: "reject-once".into(),
                },
            },
        ),
        (
            "answered-cancelled",
            Event::Answered {
                id: id(5),
                outcome: PermissionOutcome::Cancelled,
            },
        ),
        ("queue-empty", Event::Queue { slot: Slot::Empty }),
        (
            "queue-waiting",
            Event::Queue {
                slot: Slot::waiting("and then the tests"),
            },
        ),
        // OpenSpec change `agents-prompt-context`: a prompt's attachments,
        // in an entry and in both slots that hold a prompt.
        (
            "added-user-attachments",
            added(
                1,
                Entry::User {
                    text: "why does this fail?".into(),
                    attachments: attachments(),
                    point: None,
                    steered: false,
                },
            ),
        ),
        // OpenSpec change `agents-prompt-ghost-text-send-now`, its design
        // decision 9: a message the agent took into its running turn.
        ("added-user-steered", added(4, Entry::steered("also update the changelog"))),
        (
            "queue-waiting-attachments",
            Event::Queue {
                slot: Slot::Waiting {
                    text: "and then the tests".into(),
                    attachments: attachments(),
                },
            },
        ),
        (
            "queue-held-attachments",
            Event::Queue {
                slot: Slot::Held {
                    text: "and then the tests".into(),
                    reason: HoldReason::Cancelled,
                    attachments: attachments(),
                },
            },
        ),
        // OpenSpec change `agents-prompt-images`: an image attachment of
        // each type, in an entry and in a waiting slot.
        (
            "added-user-images",
            added(
                1,
                Entry::User {
                    text: "what is wrong here?".into(),
                    attachments: images(),
                    point: None,
                    steered: false,
                },
            ),
        ),
        (
            "queue-waiting-images",
            Event::Queue {
                slot: Slot::Waiting {
                    text: "and this one?".into(),
                    attachments: images(),
                },
            },
        ),
        // OpenSpec change `agents-prompt-paste-attachment`: attachments with
        // a place in the text, in an entry and in each slot that holds a
        // prompt.
        (
            "added-user-placed",
            added(
                1,
                Entry::User {
                    text: placed().0,
                    attachments: placed().1,
                    point: None,
                    steered: false,
                },
            ),
        ),
        (
            "queue-waiting-placed",
            Event::Queue {
                slot: Slot::Waiting {
                    text: placed().0,
                    attachments: placed().1,
                },
            },
        ),
        (
            "queue-held-placed",
            Event::Queue {
                slot: Slot::Held {
                    text: placed().0,
                    reason: HoldReason::Cancelled,
                    attachments: placed().1,
                },
            },
        ),
        (
            "queue-sending-placed",
            Event::Queue {
                slot: Slot::Sending {
                    text: placed().0,
                    attachments: placed().1,
                    how: SendingHow::Stopping,
                },
            },
        ),
        ("queue-held-cancelled", held(HoldReason::Cancelled)),
        ("queue-held-failed", held(HoldReason::Failed)),
        (
            "queue-held-stopped",
            held(HoldReason::Stopped {
                stop: StopReason::MaxTokens,
            }),
        ),
        ("queue-held-login-required", held(HoldReason::LoginRequired)),
        ("queue-held-agent-stopped", held(HoldReason::AgentStopped)),
        ("queue-held-output-lost", held(HoldReason::OutputLost)),
        // OpenSpec change `agents-prompt-ghost-text-send-now`: a prompt
        // being sent now, both ways, and one the agent may have.
        ("queue-held-unconfirmed", held(HoldReason::Unconfirmed)),
        (
            "queue-sending-steering-attachments",
            Event::Queue {
                slot: Slot::Sending {
                    text: "and then the tests".into(),
                    attachments: attachments(),
                    how: SendingHow::Steering,
                },
            },
        ),
        (
            "queue-sending-stopping",
            Event::Queue {
                slot: Slot::sending("and then the tests", SendingHow::Stopping),
            },
        ),
        ("agent-turn-idle", Event::AgentTurn { state: AgentTurn::Idle }),
        ("agent-turn-running", Event::AgentTurn { state: AgentTurn::Running }),
        ("agent-turn-stopping", Event::AgentTurn { state: AgentTurn::Stopping }),
        ("turn-idle", turn(TurnState::Idle)),
        ("turn-working", turn(TurnState::Working)),
        ("turn-blocked", turn(TurnState::Blocked)),
        ("turn-cancelling", turn(TurnState::Cancelling)),
        ("turn-ended-end-turn", ended(StopReason::EndTurn)),
        ("turn-ended-max-tokens", ended(StopReason::MaxTokens)),
        (
            "turn-ended-max-turn-requests",
            ended(StopReason::MaxTurnRequests),
        ),
        ("turn-ended-refusal", ended(StopReason::Refusal)),
        ("turn-ended-cancelled", ended(StopReason::Cancelled)),
        (
            "turn-ended-other",
            ended(StopReason::Other {
                name: "context_full".into(),
            }),
        ),
        (
            "turn-failed",
            turn(TurnState::failed("rate limited")),
        ),
        // Added by `agents-quota-status` (its design decision 5), amending
        // protocol 4 in place by the user's rule: a turn the agent refused
        // at a usage limit, every part of the limit named.
        (
            "turn-failed-limit",
            turn(TurnState::Failed {
                message: "Quota exceeded".into(),
                limit: Some(LimitHit {
                    pool: Some("plan".into()),
                    meter: Some("five_hour".into()),
                    resets_at: Some(1_797_577_800),
                }),
            }),
        ),
        ("agent-starting", agent(AgentState::starting())),
        ("agent-starting-opening", agent(AgentState::starting_in(StartStage::Opening))),
        ("agent-starting-continuing", agent(AgentState::starting_in(StartStage::Continuing))),
        ("agent-starting-applying", agent(AgentState::starting_in(StartStage::Applying))),
        (
            "agent-ready",
            agent(AgentState::Ready {
                name: Some("fake-acp-agent".into()),
                version: Some("1.0.0".into()),
                steering: false,
            }),
        ),
        (
            "agent-ready-unnamed",
            agent(AgentState::Ready {
                name: None,
                version: None,
                steering: false,
            }),
        ),
        // OpenSpec change `agents-prompt-ghost-text-send-now`: an agent
        // that takes a message into its running turn.
        (
            "agent-ready-steering",
            agent(AgentState::Ready {
                name: Some("fake-acp-agent".into()),
                version: Some("1.0.0".into()),
                steering: true,
            }),
        ),
        (
            "agent-login-required",
            agent(AgentState::LoginRequired {
                message: "run agent login".into(),
                methods: Vec::new(),
            }),
        ),
        (
            "agent-failed",
            agent(AgentState::Failed {
                message: "the agent supports ACP versions 2; Brindle speaks 1".into(),
            }),
        ),
        (
            "agent-exited",
            agent(AgentState::Exited {
                code: Some(1),
                stderr: "fatal: no model\n".into(),
            }),
        ),
        (
            "agent-exited-by-signal",
            agent(AgentState::Exited {
                code: None,
                stderr: String::new(),
            }),
        ),
        (
            "trimmed",
            Event::Trimmed {
                through: id(40),
                dropped: 40,
            },
        ),
        // Added by `agents-session-recovery`, within protocol 4 before it
        // shipped (its design decision 9).
        (
            "agent-lost",
            agent(AgentState::Lost {
                message: "its holder ended".into(),
            }),
        ),
        (
            "conversation-resume-and-load",
            conversation("sess-1", Continuation::ResumeAndLoad),
        ),
        // Added by `agents-session-list`, within protocol 4 before it
        // shipped (its design decision 9).
        ("agent-choosing", agent(AgentState::Choosing { message: None })),
        (
            "agent-choosing-refused",
            agent(AgentState::Choosing {
                message: Some("no such session".into()),
            }),
        ),
        (
            "conversation-resume",
            conversation("sess-2", Continuation::Resume),
        ),
        (
            "conversation-load",
            conversation("sess-3", Continuation::Load),
        ),
        (
            "conversation-neither",
            conversation("sess-4", Continuation::Neither),
        ),
        // Added by `agents-login`, within protocol 4 before it shipped (its
        // design decision 2).
        (
            "agent-login-required-methods",
            agent(AgentState::LoginRequired {
                message: "Authentication required".into(),
                methods: vec![
                    LoginMethod {
                        id: "oauth-personal".into(),
                        name: "Log in with Google".into(),
                        description: None,
                        kind: LoginKind::Agent,
                    },
                    LoginMethod {
                        id: "api-key".into(),
                        name: "API Key".into(),
                        description: Some("Use an API key".into()),
                        kind: LoginKind::Agent,
                    },
                ],
            }),
        ),
        (
            "agent-login-required-terminal",
            agent(AgentState::LoginRequired {
                message: "Authentication required".into(),
                methods: vec![LoginMethod {
                    id: "cli-login".into(),
                    name: "Log in from the terminal".into(),
                    description: Some("Paste a code from your browser".into()),
                    kind: LoginKind::Terminal {
                        args: vec!["login".into()],
                        env: BTreeMap::from([
                            ("LOGIN_MODE".into(), "device".into()),
                            ("NO_BROWSER".into(), "1".into()),
                        ]),
                    },
                }],
            }),
        ),
        (
            "agent-logging-in",
            agent(AgentState::LoggingIn {
                method: "oauth-personal".into(),
                name: "Log in with Google".into(),
            }),
        ),
        // Added by `agents-session-title`, within protocol 4 before it
        // shipped (its design decision 1): the untitled conversations above
        // encode as before.
        (
            "conversation-titled",
            titled(
                "sess-5",
                Continuation::ResumeAndLoad,
                "Hello.txt file creation",
            ),
        ),
        // Added by `agents-session-info`, within protocol 4 before it
        // shipped (its design decision 1): a conversation's usage, and an
        // agent that takes a title.
        (
            "conversation-usage",
            Event::Conversation {
                conversation: Conversation {
                    usage: Some(ContextUsage {
                        used: 29754,
                        size: 400000,
                    }),
                    ..conversation_of("sess-6", Continuation::Resume)
                },
            },
        ),
        (
            "conversation-retitle",
            Event::Conversation {
                conversation: Conversation {
                    title: Some("Build".into()),
                    retitle: true,
                    ..conversation_of("sess-7", Continuation::ResumeAndLoad)
                },
            },
        ),
        // Its decision 14: everything else the agent said of the session,
        // the time and cost typed, the rest as sent (Codex's thread status,
        // Claude's model and rate limits, from the captures).
        (
            "conversation-details",
            Event::Conversation {
                conversation: Conversation {
                    title: Some("Single word OK reply".into()),
                    usage: Some(ContextUsage {
                        used: 43661,
                        size: 1000000,
                    }),
                    details: Box::new(SessionDetails {
                        updated_at: Some("2026-11-28T19:06:34.589Z".into()),
                        cost: Some(Cost {
                            amount: serde_json::Number::from_f64(0.1044066).expect("finite"),
                            currency: "USD".into(),
                        }),
                        info: object(json!({"_meta": {"codex": {"threadStatus": {"type": "idle"}}}})),
                        usage: object(json!({"_meta": {
                            "_claude/model": "claude-sonnet-5-5",
                            "_claude/origin": {"kind": "human"},
                            "_claude/rateLimit": {"status": "allowed_warning", "resetsAt": 1796356800,
                                "rateLimitType": "seven_day", "utilization": 0.59}}})),
                        files: serde_json::Map::new(),
                        omitted: 2,
                        quota: None,
                        login: None,
                        spent: Vec::new(),
                    }),
                    ..conversation_of("sess-8", Continuation::ResumeAndLoad)
                },
            },
        ),
        // Added by `agents-usage-codex`, within protocol 4 before it
        // shipped (its design decision 6): what the server read beside the
        // agent, Codex's `rate_limits` as capture C1 recorded them.
        (
            "conversation-files",
            Event::Conversation {
                conversation: Conversation {
                    details: Box::new(SessionDetails {
                        files: object(json!({"codex": {
                            "rate_limits": {
                                "limit_id": "codex", "limit_name": null,
                                "primary": {"used_percent": 9.0, "window_minutes": 43200, "resets_at": 1798167105},
                                "secondary": null,
                                "credits": {"has_credits": false, "unlimited": false, "balance": null},
                                "individual_limit": null, "spend_control_reached": null,
                                "plan_type": "free", "rate_limit_reached_type": null},
                            "timestamp": "2026-12-11T14:23:10.029Z"}})),
                        ..SessionDetails::default()
                    }),
                    ..conversation_of("01a2238d-b7e9-7032-a977-e0b568f07971", Continuation::Resume)
                },
            },
        ),
        // Added by `agents-usage-copilot` (its design decision 6), with no
        // change to the format: Copilot's sums under `files`, as the server
        // keeps them from capture P1's three records.
        (
            "conversation-files-copilot",
            Event::Conversation {
                conversation: Conversation {
                    details: Box::new(SessionDetails {
                        files: object(json!({"copilot": {
                            "credits_nano": 230_286_000_u64, "cost": 3.0, "records": 3,
                            "status": "complete", "timestamp": "2026-12-11T14:40:41.988Z"}})),
                        ..SessionDetails::default()
                    }),
                    ..conversation_of("00000000-0000-4000-8000-000000000001", Continuation::Load)
                },
            },
        ),
        // Added by `agents-billing-plan` (its design decisions 1 and 6),
        // amending protocol 4 in place by the user's rule: the agent's
        // login, and the conversation's total cost each way it was paid
        // for.
        (
            "conversation-billing",
            Event::Conversation {
                conversation: Conversation {
                    details: Box::new(SessionDetails {
                        cost: Some(Cost {
                            amount: serde_json::Number::from_f64(0.12).expect("finite"),
                            currency: "USD".into(),
                        }),
                        login: Some(Login {
                            kind: AccountKind::Subscription,
                            plan: Some("max".into()),
                            label: Some("Claude Max".into()),
                        }),
                        spent: vec![
                            SpentCost { billing: Billing::Billed, currency: "USD".into(), nano: Nano::new(420_000_000) },
                            SpentCost { billing: Billing::Subscription, currency: "USD".into(), nano: Nano::new(100_000_000) },
                            SpentCost { billing: Billing::Unknown, currency: "EUR".into(), nano: Nano::new(200_000_000) },
                        ],
                        ..SessionDetails::default()
                    }),
                    ..conversation_of("sess-9", Continuation::ResumeAndLoad)
                },
            },
        ),
        // Added by `agents-quota-status` (its design decision 3), amending
        // protocol 4 in place by the user's rule: the agent's quota as the
        // server keeps it, Claude's three pools from the JOB C capture,
        // every field of a meter, its keys ACP doesn't define, and what was
        // left out.
        (
            "conversation-quota",
            Event::Conversation {
                conversation: Conversation {
                    details: Box::new(SessionDetails {
                        quota: Some(QuotaSnapshot {
                            source: QuotaSource::Acp,
                            observed_at: 1_797_570_018,
                            pools: vec![
                                QuotaPool {
                                    id: "plan".into(),
                                    label: Some("Plan usage".into()),
                                    description: None,
                                    url: Some("https://claude.ai/settings/usage".into()),
                                    state: PoolState::Available,
                                    meters: vec![
                                        QuotaMeter {
                                            id: "five_hour".into(),
                                            label: Some("5-hour limit".into()),
                                            window: WindowLength::Minutes(300),
                                            share: Some(Share::from_tenths(106)),
                                            amounts: None,
                                            resets_at: Some(1_797_577_800),
                                            status: MeterStatus::Ok,
                                            extra: object(json!({"_meta": {"x": 1}, "tier": "pro"})),
                                        },
                                        QuotaMeter {
                                            id: "seven_day".into(),
                                            label: Some("Weekly limit".into()),
                                            window: WindowLength::Minutes(10_080),
                                            share: Some(Share::from_tenths(14)),
                                            amounts: None,
                                            resets_at: Some(1_798_171_200),
                                            status: MeterStatus::Warning,
                                            extra: Map::new(),
                                        },
                                    ],
                                    extra: Map::new(),
                                },
                                QuotaPool {
                                    id: "seven_day_fable".into(),
                                    label: Some("Fable weekly".into()),
                                    description: None,
                                    url: None,
                                    state: PoolState::Exhausted,
                                    meters: vec![QuotaMeter {
                                        id: "seven_day".into(),
                                        label: None,
                                        window: WindowLength::Months(1),
                                        share: Some(Share::from_tenths(1000)),
                                        amounts: Some(Amounts {
                                            used_nano: Some(Nano::new(12_400_000_000)),
                                            limit_nano: Some(Nano::new(50_000_000_000)),
                                            remaining_nano: Some(Nano::new(37_600_000_000)),
                                            unit: Unit::Currency("USD".into()),
                                        }),
                                        resets_at: None,
                                        status: MeterStatus::Exceeded,
                                        extra: Map::new(),
                                    }],
                                    extra: object(json!({"_meta": {"y": true}})),
                                },
                                QuotaPool {
                                    id: "extra_usage".into(),
                                    label: Some("Extra usage".into()),
                                    description: Some("Disabled by your organization".into()),
                                    url: None,
                                    state: PoolState::Unavailable,
                                    meters: Vec::new(),
                                    extra: Map::new(),
                                },
                            ],
                            extra: object(json!({"_meta": {"z": 2}})),
                            omitted: 1,
                        }),
                        ..SessionDetails::default()
                    }),
                    ..conversation_of("bae7940c-ab03-42e9-92ae-835b603794b9", Continuation::ResumeAndLoad)
                },
            },
        ),
        // Added by `agents-log-paging`, within protocol 4 before it shipped
        // (its design decision 2): a page's window.
        (
            "window",
            Event::Window {
                from: id(120),
                earlier: 79,
            },
        ),
        // Added by `agents-tool-content`, within protocol 4 before it
        // shipped (its design decision 8).
        (
            "added-tool-content",
            added(
                4,
                Entry::Tool {
                    call: "call_1".into(),
                    title: "Edit main.rs".into(),
                    kind: ToolKind::Edit,
                    status: ToolStatus::Completed,
                    content: vec![
                        ToolItem::Text {
                            text: "```\nok\n```".into(),
                            cut: true,
                        },
                        change(
                            FileOp::Modify,
                            "/p/main.rs",
                            vec![Hunk {
                                old_start: 10,
                                new_start: 10,
                                lines: vec![
                                    DiffLine::Context("fn main() {".into()),
                                    DiffLine::Removed("    old();".into()),
                                    DiffLine::Added("    new();".into()),
                                ],
                            }],
                            2,
                        ),
                        change(FileOp::Add, "/p/new.txt", Vec::new(), 0),
                        change(FileOp::Delete, "/p/old.txt", Vec::new(), 0),
                        change(
                            FileOp::Move {
                                from: "/p/a.rs".into(),
                            },
                            "/p/b.rs",
                            Vec::new(),
                            0,
                        ),
                        change(
                            FileOp::Copy {
                                from: "/p/c.rs".into(),
                            },
                            "/p/d.rs",
                            Vec::new(),
                            0,
                        ),
                        change(
                            FileOp::Other {
                                name: "chmod".into(),
                            },
                            "/p/e.sh",
                            Vec::new(),
                            0,
                        ),
                        ToolItem::Output(Output {
                            command: Some("cargo test".into()),
                            cwd: Some("/p".into()),
                            text: "test result: ok\n".into(),
                            omitted: 4096,
                            partial: true,
                            exit: Some(Exit::Code { code: 0 }),
                        }),
                        ToolItem::Output(Output {
                            command: None,
                            cwd: None,
                            text: String::new().into(),
                            omitted: 0,
                            partial: false,
                            exit: Some(Exit::Signal {
                                name: "KILL".into(),
                            }),
                        }),
                    ],
                    more: 3,
                    locations: vec![
                        Location {
                            path: "/p/main.rs".into(),
                            line: Some(10),
                        },
                        Location {
                            path: "/p/b.rs".into(),
                            line: None,
                        },
                    ],
                    input: Some("{\n  \"path\": \"/p/main.rs\"\n}".into()),
                    result: Some("done".into()),
                    hint: None,
                    backgrounded: false,
                },
            ),
        ),
        (
            "tool-items-replaced",
            tool_items(0, vec![text_item("a"), text_item("b")]),
        ),
        (
            "tool-items-appended",
            tool_items(
                2,
                vec![ToolItem::Output(Output {
                    command: None,
                    cwd: Some("/p".into()),
                    text: String::new().into(),
                    omitted: 0,
                    partial: false,
                    exit: None,
                })],
            ),
        ),
        ("tool-items-cleared", tool_items(0, Vec::new())),
        (
            "tool-output",
            Event::ToolOutput {
                id: id(4),
                item: 2,
                text: "running 3 tests\n".into(),
                exit: None,
            },
        ),
        (
            "tool-output-exit",
            Event::ToolOutput {
                id: id(4),
                item: 2,
                text: "test result: FAILED\n".into(),
                exit: Some(Exit::Code { code: 101 }),
            },
        ),
        (
            "tool-changed-locations",
            changed_content(
                Some(vec![Location {
                    path: "/p/main.rs".into(),
                    line: Some(3),
                }]),
                None,
                None,
                None,
            ),
        ),
        (
            "tool-changed-input",
            changed_content(None, Some(Some("{\"command\":\"ls\"}".into())), None, None),
        ),
        (
            "tool-changed-result",
            changed_content(None, None, Some(None), None),
        ),
        (
            "tool-changed-more",
            changed_content(None, None, None, Some(5)),
        ),
        (
            "commands",
            Event::Commands {
                page: ListPage::WHOLE,
                commands: vec![
                    SlashCommand {
                        name: "compact".into(),
                        description: "Free up context by summarizing the conversation".into(),
                        hint: Some("<optional custom summarization instructions>".into()),
                        skill: None,
                        sets: None,
                        prefix: false,
                    },
                    SlashCommand {
                        name: "context".into(),
                        description: "Show current context usage".into(),
                        hint: None,
                        skill: None,
                        sets: None,
                        prefix: false,
                    },
                ],
            },
        ),
        ("commands-empty", Event::commands(vec![])),
        (
            "options",
            Event::Options {
                more: None,
                page: ListPage::WHOLE,
                options: vec![
                    select_option(
                        "mode",
                        "Mode",
                        OptionCategory::Mode,
                        "default",
                        vec![choice("default", "Default", None), choice("plan", "Plan", None)],
                    ),
                    select_option(
                        "model",
                        "Model",
                        OptionCategory::Model,
                        "opus",
                        vec![
                            choice("opus", "Opus", Some("Large")),
                            choice("sonnet", "Sonnet", Some("Large")),
                            choice("haiku", "Haiku", Some("Small")),
                        ],
                    ),
                    select_option(
                        "effort",
                        "Effort",
                        OptionCategory::ThoughtLevel,
                        "medium",
                        vec![choice("low", "Low", None), choice("medium", "Medium", None)],
                    ),
                    select_option(
                        "context",
                        "Context",
                        OptionCategory::ModelConfig,
                        "200k",
                        vec![choice("200k", "200k", None)],
                    ),
                    SessionOption {
                        id: "fast".into(),
                        name: "Fast mode".into(),
                        description: Some("Answers sooner".into()),
                        category: OptionCategory::Other {
                            name: "speed".into(),
                        },
                        kind: OptionControl::Toggle { on: false },
                        default: None,
                        recommended: None,
                    },
                ],
            },
        ),
        ("options-empty", Event::options(vec![])),
        // OpenSpec change `agents-bounds-no-silent-loss`, decision 5:
        // protocol 4, amended. A page of a list in several, and a page
        // continuing a select's choices.
        (
            "commands-page",
            Event::Commands {
                page: ListPage { index: 1, count: 3 },
                commands: vec![SlashCommand {
                    name: "context".into(),
                    description: "Show current context usage".into(),
                    hint: None,
                    skill: None,
                    sets: None,
                    prefix: false,
                }],
            },
        ),
        (
            "options-more",
            Event::Options {
                more: Some(MoreChoices {
                    option: "model".into(),
                    choices: vec![choice("haiku", "Haiku", None)],
                }),
                page: ListPage { index: 1, count: 2 },
                options: vec![select_option(
                    "mode",
                    "Mode",
                    OptionCategory::Mode,
                    "default",
                    vec![choice("default", "Default", None)],
                )],
            },
        ),
        // OpenSpec change `agents-ui-reference-gaps`: protocol 4, amended.
        (
            "options-default",
            Event::Options {
                more: None,
                page: ListPage::WHOLE,
                options: vec![SessionOption {
                    default: Some(OptionDefault {
                        choice: "default".into(),
                        resolves_to: "high".into(),
                    }),
                    ..select_option(
                        "effort",
                        "Effort",
                        OptionCategory::ThoughtLevel,
                        "default",
                        vec![
                            choice("default", "Default", None),
                            choice("high", "High", None),
                            choice("low", "Low", None),
                        ],
                    )
                }],
            },
        ),
        // OpenSpec change `agents-plans`: protocol 4, amended.
        (
            "plan-items",
            Event::Plan {
                plan: Plan {
                    id: String::new(),
                    body: PlanBody::Items {
                        items: vec![
                            plan_item("Read the test", ItemStatus::Completed, Priority::High),
                            plan_item("Fix it", ItemStatus::InProgress, Priority::Medium),
                            plan_item("Run the tests", ItemStatus::Pending, Priority::Low),
                            plan_item("Ask first", ItemStatus::Cancelled, Priority::Medium),
                            plan_item(
                                "Later",
                                ItemStatus::Other { name: "blocked".into() },
                                Priority::Other { name: "urgent".into() },
                            ),
                        ],
                        omitted: 0,
                    },
                },
            },
        ),
        (
            "plan-items-omitted",
            Event::Plan {
                plan: Plan {
                    id: "steps".into(),
                    body: PlanBody::Items {
                        items: vec![plan_item("Step 1", ItemStatus::Pending, Priority::Medium)],
                        omitted: 44,
                    },
                },
            },
        ),
        (
            "plan-markdown",
            Event::Plan {
                plan: Plan {
                    id: "design".into(),
                    body: PlanBody::Markdown {
                        text: "# Migration\n\nMove the store.".into(),
                        path: Some("/home/u/src/PLAN.md".into()),
                        cut: false,
                    },
                },
            },
        ),
        (
            "plan-markdown-no-path-cut",
            Event::Plan {
                plan: Plan {
                    id: "notes".into(),
                    body: PlanBody::Markdown {
                        text: "Some notes".into(),
                        path: None,
                        cut: true,
                    },
                },
            },
        ),
        ("plan-removed", Event::PlanRemoved { id: "design".into() }),
        // OpenSpec change `agents-air-extensions`: protocol 4, amended in
        // place (its design decision 14). Failure records (decision 7).
        (
            "added-failure-error",
            added(
                11,
                Entry::Failure(Failure {
                    incident: "p1:error".into(),
                    revision: 1,
                    category: FailureCategory::Limit,
                    severity: Severity::Error,
                    title: "You've hit your usage limit.".into(),
                    details: Some("Resets at 6 pm.".into()),
                    reason: Some("rate_limit".into()),
                    actions: vec![FailureAction::Retry, FailureAction::Login, FailureAction::NewSession],
                }),
            ),
        ),
        (
            "added-failure-warning",
            added(
                11,
                Entry::Failure(failure("t1:error", 1, FailureCategory::Service, Severity::Warning)),
            ),
        ),
        (
            "revised",
            Event::Revised {
                id: id(11),
                failure: Failure {
                    details: Some("Claude is overloaded.".into()),
                    actions: vec![FailureAction::Retry],
                    ..failure("t1:error", 2, FailureCategory::Request, Severity::Error)
                },
            },
        ),
        (
            "revised-connection",
            Event::Revised {
                id: id(11),
                failure: failure("t1:error", 3, FailureCategory::Connection, Severity::Error),
            },
        ),
        (
            "revised-unknown",
            Event::Revised {
                id: id(11),
                failure: failure("t1:error", 4, FailureCategory::Unknown, Severity::Warning),
            },
        ),
        // Compactions (decision 11).
        (
            "added-compaction",
            added(
                12,
                Entry::Compaction {
                    compaction: "c1".into(),
                    status: CompactionStatus::InProgress,
                    facts: CompactionFacts {
                        trigger: Some(CompactionTrigger::Manual),
                        ..CompactionFacts::default()
                    },
                    error: None,
                    summary: String::new(),
                },
            ),
        ),
        (
            "added-compaction-summary",
            added(
                12,
                Entry::Compaction {
                    compaction: "c2".into(),
                    status: CompactionStatus::Completed,
                    facts: CompactionFacts::default(),
                    error: None,
                    summary: "The user asked for notes.md".into(),
                },
            ),
        ),
        (
            "compacted",
            Event::Compacted {
                id: id(12),
                status: CompactionStatus::Completed,
                facts: CompactionFacts {
                    trigger: Some(CompactionTrigger::Automatic),
                    before: Some(180_000),
                    after: Some(42_000),
                    took_ms: Some(5_300),
                },
                error: None,
                clear_summary: false,
            },
        ),
        (
            "compacted-failed",
            Event::Compacted {
                id: id(12),
                status: CompactionStatus::Failed,
                facts: CompactionFacts::default(),
                error: Some("context too large".into()),
                clear_summary: false,
            },
        ),
        (
            "compacted-cancelled",
            Event::Compacted {
                id: id(12),
                status: CompactionStatus::Cancelled,
                facts: CompactionFacts {
                    trigger: Some(CompactionTrigger::Idle),
                    ..CompactionFacts::default()
                },
                error: None,
                clear_summary: false,
            },
        ),
        (
            "compacted-other-clear",
            Event::Compacted {
                id: id(12),
                status: CompactionStatus::Other { name: "paused".into() },
                facts: CompactionFacts {
                    trigger: Some(CompactionTrigger::Other { name: "budget".into() }),
                    ..CompactionFacts::default()
                },
                error: None,
                clear_summary: true,
            },
        ),
        // The predicted prompt (decision 8).
        (
            "suggested",
            Event::Suggested {
                text: Some("Run the tests".into()),
            },
        ),
        ("suggested-cleared", Event::Suggested { text: None }),
        // Added by `agents-clear-rename`, within protocol 4 before it
        // shipped (its design decision 2).
        ("cleared", Event::Cleared { through: id(12), listed: false }),
        // Added by `agents-air-session-management`, within protocol 4
        // before it shipped (its design decision 13): a user entry's point,
        // a point changed and cleared, a rewind, and a conversation whose
        // agent forks.
        (
            "added-user-point",
            added(
                3,
                Entry::User {
                    text: "Say two".into(),
                    attachments: Vec::new(),
                    point: Some(Point {
                        cursor: "before:9a4c5158-d871-46ce-925f-03446949d9b0".into(),
                        uses: PointUse::ForkAndRewind,
                    }),
                    steered: false,
                },
            ),
        ),
        (
            "pointed",
            Event::Pointed {
                id: id(3),
                point: Some(Point {
                    cursor: "before:01a26784-5d8f-7492-bda6-854abfda3ac9".into(),
                    uses: PointUse::Fork,
                }),
            },
        ),
        (
            "pointed-rewind",
            Event::Pointed {
                id: id(3),
                point: Some(Point {
                    cursor: "c2".into(),
                    uses: PointUse::Rewind,
                }),
            },
        ),
        ("pointed-none", Event::Pointed { id: id(3), point: None }),
        ("rewound", Event::Rewound { from: id(3) }),
        // `agents-air-background-work`, its design decision 14: within
        // protocol 4 before it shipped.
        (
            "child",
            Event::Child {
                child: Child {
                    call: Some(id(4)),
                    ..child_of(1, ChildState::Running)
                },
            },
        ),
        (
            "child-blocked",
            Event::Child {
                child: Child {
                    parent: Some(ThreadId(1)),
                    ..child_of(2, ChildState::Blocked)
                },
            },
        ),
        ("child-ended-completed", child_ended(ChildEnd::Completed)),
        ("child-ended-failed", child_ended(ChildEnd::Failed)),
        ("child-ended-cancelled", child_ended(ChildEnd::Cancelled)),
        ("child-ended-disconnected", child_ended(ChildEnd::Disconnected)),
        ("child-ended-other", child_ended(ChildEnd::Other { name: "timed_out".into() })),
        // `agents-breadcrumb-menus`, its design decisions 4 and 5: protocol
        // 4 amended in place, with the `log` a subagent's record had gone.
        (
            "asked",
            Event::Asked(Box::new(Ask {
                thread: ThreadId(1),
                entry: id(7),
                request: asked_permission(),
                call: Some(Entry::Tool {
                    call: "toolu_1".into(),
                    title: "npm test".into(),
                    kind: ToolKind::Execute,
                    status: ToolStatus::Pending,
                    content: Vec::new(),
                    more: 0,
                    locations: Vec::new(),
                    input: Some(r#"{"command":"npm test"}"#.into()),
                    result: None,
                    hint: None,
                    backgrounded: false,
                }),
            })),
        ),
        (
            "asked-without-its-call",
            Event::Asked(Box::new(Ask {
                thread: ThreadId(2),
                entry: id(7),
                request: asked_permission(),
                call: None,
            })),
        ),
        ("ask-settled", Event::AskSettled { thread: ThreadId(1), entry: id(7) }),
        ("cut", Event::Cut { id: id(3), entry: Entry::agent("the end of a long message") }),
        // `agents-mcp-server`, its design decisions 8 and 9: protocol 4
        // amended in place.
        (
            "added-sent",
            added(
                8,
                Entry::Sent {
                    caption: Some("Before and after".into()),
                    files: SentFiles::Looked { files: sent_files() },
                },
            ),
        ),
        (
            "added-sent-looking",
            added(
                9,
                Entry::Sent {
                    caption: None,
                    files: SentFiles::Looking {
                        files: sent_files().into_iter().map(|SentFile { name, path, .. }| SentPath { name, path }).collect(),
                    },
                },
            ),
        ),
        ("sent-looked", Event::SentLooked { id: id(9), files: sent_files() }),
        // `agents-sent-files`, its design decision 1: what was kept of each.
        (
            "added-sent-copied",
            added(8, Entry::Sent { caption: None, files: SentFiles::Looked { files: copied_files() } }),
        ),
        (
            "answered-by-brindle",
            Event::Answered {
                id: id(7),
                outcome: PermissionOutcome::AllowedByBrindle { option: "allow_once".into() },
            },
        ),
        // `agents-subagent-spawn-line`, its design decision 11: where a
        // subagent was started, and resumed with a task and without one, in
        // the form `agents-messaged-line-from-call` gives them; and its
        // decision 1's, a call that sent a subagent a message.
        ("added-subagent", added(4, Entry::Subagent { thread: ThreadId(1) })),
        ("added-subagent-message", added(9, messaged(Some("Now count them")))),
        ("added-subagent-message-bare", added(9, messaged(None))),
        (
            "added-tool-hint-message",
            added(
                7,
                hinted(
                    Entry::tool("toolu_3".into(), "SendMessage".into(), ToolKind::Other, ToolStatus::Completed),
                    ToolHint::Message { thread: ThreadId(1), text: "Now count them".into() },
                ),
            ),
        ),
        (
            "tool-changed-hint-message",
            Event::ToolChanged {
                id: id(7),
                title: None,
                kind: None,
                status: None,
                locations: None,
                input: Some(Some("{}".into())),
                result: None,
                more: None,
                hint: Some(ToolHint::Message { thread: ThreadId(1), text: "Now count them".into() }),
                backgrounded: false,
            },
        ),
        (
            "task",
            Event::Task {
                task: BackgroundTask {
                    description: Some("ping localhost".into()),
                    output: Some("/tmp/claude/tasks/b1.output".into()),
                    call: Some(id(4)),
                    stoppable: true,
                    ..task_of("b1", TaskKind::Shell, TaskState::Running)
                },
            },
        ),
        ("task-workflow-paused", Event::Task { task: task_of("w1", TaskKind::Workflow, TaskState::Paused) }),
        (
            "task-monitor-completed",
            Event::Task {
                task: BackgroundTask {
                    summary: Some("3 checks passed".into()),
                    ..task_of("m1", TaskKind::Monitor, TaskState::Completed)
                },
            },
        ),
        (
            "task-task-failed",
            Event::Task {
                task: BackgroundTask {
                    thread: Some(ThreadId(1)),
                    ..task_of("t1", TaskKind::Task, TaskState::Failed)
                },
            },
        ),
        (
            "task-turn-stopped",
            Event::Task { task: task_of("autonomous-turn-1", TaskKind::Turn, TaskState::Stopped) },
        ),
        (
            "task-other-lost",
            Event::Task { task: task_of("x1", TaskKind::Other { name: "cron".into() }, TaskState::Lost) },
        ),
        ("task-removed", Event::TaskRemoved { id: "b1".into() }),
        (
            "goal",
            Event::Goal {
                goal: Some(Goal {
                    tokens: Some(6149),
                    budget: Some(50_000),
                    seconds: Some(17),
                    actions: vec![GoalAction::Pause, GoalAction::Resume, GoalAction::Clear],
                    ..goal_of(GoalStatus::Active)
                }),
            },
        ),
        (
            "goal-paused",
            Event::Goal {
                goal: Some(Goal {
                    actions: vec![GoalAction::Clear],
                    ..goal_of(GoalStatus::Paused)
                }),
            },
        ),
        ("goal-blocked", Event::Goal { goal: Some(goal_of(GoalStatus::Blocked)) }),
        ("goal-limited", Event::Goal { goal: Some(goal_of(GoalStatus::Limited)) }),
        ("goal-complete", Event::Goal { goal: Some(goal_of(GoalStatus::Complete)) }),
        ("goal-cleared", Event::Goal { goal: None }),
        ("remote-control-off", Event::RemoteControl { state: Some(RemoteControl::Off) }),
        ("remote-control-on", Event::RemoteControl { state: Some(RemoteControl::On { link: None }) }),
        (
            "remote-control-on-link",
            Event::RemoteControl {
                state: Some(RemoteControl::On { link: RemoteLink::parse("https://claude.ai/code/session_1") }),
            },
        ),
        ("remote-control-turning-on", Event::RemoteControl { state: Some(RemoteControl::Changing { on: true }) }),
        ("remote-control-turning-off", Event::RemoteControl { state: Some(RemoteControl::Changing { on: false }) }),
        ("remote-control-unknown", Event::RemoteControl { state: None }),
        // `agents-permission-rules`, its design decisions 7, 8, and 11.
        ("rules", Event::Rules { state: Some(RulesState { allow: 4, ask: 1, deny: 2, ..Default::default() }) }),
        (
            "rules-paused",
            Event::Rules { state: Some(RulesState { allow: 4, ask: 1, deny: 2, paused: true, broken: Vec::new() }) },
        ),
        (
            "rules-broken",
            Event::Rules {
                state: Some(RulesState { deny: 2, broken: vec![RuleList::Global, RuleList::Profile], ..Default::default() }),
            },
        ),
        ("rules-none", Event::Rules { state: None }),
        ("answered-by-a-rule", ruled("allow_once", RuleList::Global, 1, Some("cargo test"), RuleDecision::Allow)),
        ("answered-by-a-rule-denied", ruled("reject_once", RuleList::Profile, 3, None, RuleDecision::Deny)),
        // OpenSpec change `agents-rules-joined-commands`: protocol 4, amended.
        (
            "answered-by-two-rules",
            ruled_by_parts(vec![
                RuleRef { list: RuleList::Global, number: 1, name: Some("tests".into()), decision: RuleDecision::Allow },
                RuleRef { list: RuleList::Profile, number: 1, name: None, decision: RuleDecision::Allow },
            ]),
        ),
        (
            "answered-by-the-most-rules",
            ruled_by_parts(
                (1..=32).map(|number| RuleRef { list: RuleList::Global, number, name: None, decision: RuleDecision::Allow }).collect(),
            ),
        ),
        ("added-permission-by-hand-unread", by_hand(ByHand::Unread)),
        ("added-permission-by-hand-asked-again", by_hand(ByHand::AskedAgain)),
        ("added-permission-by-hand-too-large", by_hand(ByHand::TooLarge)),
        ("added-permission-by-hand-more-than-one", by_hand(ByHand::MoreThanOne)),
        ("added-permission-by-hand-unknown-field", by_hand(ByHand::UnknownField { name: "cmd".into() })),
        ("added-permission-by-hand-paths", by_hand(ByHand::Paths)),
        ("added-permission-by-hand-plan", by_hand(ByHand::Plan)),
        ("added-permission-by-hand-own-files", by_hand(ByHand::OwnFiles)),
        ("added-permission-by-hand-options", by_hand(ByHand::Options)),
        ("added-permission-by-hand-nothing-to-suggest", by_hand(ByHand::NothingToSuggest)),
        // What a reader that doesn't know a reason makes of it.
        ("added-permission-by-hand-unknown", by_hand(ByHand::Unknown)),
        (
            "tool-backgrounded",
            added(
                4,
                Entry::Tool {
                    call: "toolu_1".into(),
                    title: "ping -n 20 127.0.0.1".into(),
                    kind: ToolKind::Execute,
                    status: ToolStatus::Completed,
                    content: Vec::new(),
                    more: 0,
                    locations: Vec::new(),
                    input: None,
                    result: None,
                    hint: None,
                    backgrounded: true,
                },
            ),
        ),
        (
            "tool-changed-backgrounded",
            Event::ToolChanged {
                id: id(4),
                title: None,
                kind: None,
                status: Some(ToolStatus::Completed),
                locations: None,
                input: None,
                result: None,
                more: None,
                hint: None,
                backgrounded: true,
            },
        ),
        (
            "hint-subagent",
            added(
                4,
                hinted(
                    Entry::tool("toolu_2".into(), "Explore".into(), ToolKind::Other, ToolStatus::InProgress),
                    ToolHint::Subagent,
                ),
            ),
        ),
        (
            "conversation-fork",
            Event::Conversation {
                conversation: Conversation {
                    fork: true,
                    ..conversation_of("sess-8", Continuation::ResumeAndLoad)
                },
            },
        ),
        // The optional fields (decisions 4, 6 and 9).
        (
            "added-permission-description",
            added(
                5,
                Entry::Permission {
                    call: Some("call_1".into()),
                    title: "Ready to code?".into(),
                    description: Some("Reason: Needed to verify the change.".into()),
                    asks: None,
                    options: vec![option("allow-once", "Allow", PermissionKind::AllowOnce)],
                    outcome: None,
                },
            ),
        ),
        // What a request asked (`agents-permission-command`): each form of
        // what it runs, the command with and without its optional fields.
        (
            "added-permission-asks-command",
            asking(Asked {
                run: Some(AskedRun::Command(AskedCommand {
                    text: "npm publish".into(),
                    cwd: Some(AskedDir {
                        path: "/srv/app".into(),
                        session: false,
                    }),
                    cut: false,
                })),
                input: Some("{\n  \"command\": \"npm publish\",\n  \"cwd\": \"/srv/app\"\n}".into()),
                by_hand: None,
            }),
        ),
        (
            "added-permission-asks-command-cut",
            asking(Asked {
                run: Some(AskedRun::Command(AskedCommand {
                    text: "make all\nmake install".into(),
                    cwd: Some(AskedDir {
                        path: "/home/u/src".into(),
                        session: true,
                    }),
                    cut: true,
                })),
                input: None,
                by_hand: None,
            }),
        ),
        (
            "added-permission-asks-unread",
            asking(Asked {
                run: Some(AskedRun::Unread),
                input: Some("[\n  \"ls\"\n]".into()),
                by_hand: None,
            }),
        ),
        (
            "added-permission-asks-missing",
            asking(Asked {
                run: Some(AskedRun::Missing),
                input: None,
                by_hand: None,
            }),
        ),
        (
            "added-permission-asks-garbled",
            asking(Asked {
                run: Some(AskedRun::Garbled),
                input: Some("{\n  \"rawInput\": {\n    \"command\": \"rm -rf x\"\n  }\n}".into()),
                by_hand: None,
            }),
        ),
        (
            "added-permission-asks-input",
            asking(Asked {
                run: None,
                input: Some("{\n  \"url\": \"https://e.example\"\n}".into()),
                by_hand: None,
            }),
        ),
        (
            "added-tool-hint-command",
            added(
                4,
                hinted(
                    Entry::tool("call_2".into(), "cargo test".into(), ToolKind::Execute, ToolStatus::Pending),
                    ToolHint::Command {
                        description: "Run the tests".into(),
                    },
                ),
            ),
        ),
        (
            "added-tool-hint-skill",
            added(
                4,
                hinted(
                    Entry::tool("call_3".into(), "Skill".into(), ToolKind::Other, ToolStatus::Completed),
                    ToolHint::Skill {
                        name: "review".into(),
                        path: Some("/home/u/.claude/skills/review/SKILL.md".into()),
                    },
                ),
            ),
        ),
        (
            "tool-changed-hint",
            Event::ToolChanged {
                id: id(4),
                title: None,
                kind: None,
                status: None,
                locations: None,
                input: None,
                result: None,
                more: None,
                hint: Some(ToolHint::Mcp {
                    server: "github".into(),
                    tool: "create_issue".into(),
                }),
                backgrounded: false,
            },
        ),
        (
            "options-recommended",
            Event::Options {
                more: None,
                page: ListPage::WHOLE,
                options: vec![
                    SessionOption {
                        recommended: Some("sonnet".into()),
                        ..select_option(
                            "model",
                            "Model",
                            OptionCategory::Model,
                            "sonnet",
                            vec![
                                OptionChoice {
                                    efforts: Some(ChoiceEfforts {
                                        values: vec!["low".into(), "medium".into(), "high".into()],
                                        recommended: "medium".into(),
                                    }),
                                    ..choice("sonnet", "Sonnet", None)
                                },
                                choice("haiku", "Haiku", None),
                            ],
                        )
                    },
                    select_option(
                        "mode",
                        "Mode",
                        OptionCategory::Mode,
                        "default",
                        vec![
                            mode_choice("default", "Default", ModeKind::Standard),
                            mode_choice("plan", "Plan", ModeKind::Plan),
                            mode_choice("auto", "Auto", ModeKind::AutoReview),
                            mode_choice("bypassPermissions", "Bypass permissions", ModeKind::FullAccess),
                        ],
                    ),
                ],
            },
        ),
        (
            "commands-skill",
            Event::Commands {
                page: ListPage::WHOLE,
                commands: vec![SlashCommand {
                    name: "review".into(),
                    description: "Review the change".into(),
                    hint: None,
                    skill: Some(SkillMark {
                        path: "/home/u/.claude/skills/review/SKILL.md".into(),
                    }),
                    sets: None,
                    prefix: false,
                }],
            },
        ),
        (
            "commands-sets",
            Event::Commands {
                page: ListPage::WHOLE,
                commands: vec![SlashCommand {
                    name: "plan".into(),
                    description: "Switch to Plan mode".into(),
                    hint: None,
                    skill: None,
                    sets: Some(SetsOption {
                        option: "collaboration_mode".into(),
                        value: "plan".into(),
                        reset: Some("default".into()),
                    }),
                    prefix: false,
                }],
            },
        ),
        (
            "plan-appended",
            Event::PlanAppended {
                id: "p1".into(),
                text: "\n2. Fix it.".into(),
                cut: false,
            },
        ),
        (
            "plan-appended-cut",
            Event::PlanAppended {
                id: "p1".into(),
                text: "\n3. Ship".into(),
                cut: true,
            },
        ),
        // `agents-form-elicitation`, its design decision 7.
        ("added-question-waiting", added(7, question(Some("call_1"), None))),
        ("added-question-answered", added(7, question(Some("call_1"), Some(question_answer())))),
        ("added-question-skipped", added(7, question(None, Some(QuestionOutcome::Skipped)))),
        ("added-question-cancelled", added(7, question(None, Some(QuestionOutcome::Cancelled)))),
        ("added-question-withdrawn", added(7, question(None, Some(QuestionOutcome::Withdrawn)))),
        (
            "added-question-formats",
            added(
                8,
                Entry::Question {
                    call: None,
                    message: "When and where?".into(),
                    form: Form {
                        title: None,
                        description: None,
                        fields: vec![
                            text_field("site", Some(TextFormat::Uri)),
                            text_field("day", Some(TextFormat::Date)),
                            text_field("at", Some(TextFormat::DateTime)),
                            text_field("note", None),
                        ],
                    },
                    outcome: None,
                },
            ),
        ),
        ("replied-answered", Event::Replied { id: id(7), outcome: question_answer() }),
        ("replied-withdrawn", Event::Replied { id: id(7), outcome: QuestionOutcome::Withdrawn }),
        // Codex's secret answers (OpenSpec change `agents-form-elicitation`,
        // decision 15): a field marked secret, and its answer hidden.
        (
            "added-question-secret",
            added(
                9,
                Entry::Question {
                    call: None,
                    message: "Your token?".into(),
                    form: Form {
                        title: None,
                        description: None,
                        fields: vec![Field {
                            secret: true,
                            required: true,
                            ..text_field("token", None)
                        }],
                    },
                    outcome: Some(hidden_answer()),
                },
            ),
        ),
        ("replied-hidden", Event::Replied { id: id(9), outcome: hidden_answer() }),
    ]
}

/// An answer to a secret field, hidden.
fn hidden_answer() -> QuestionOutcome {
    QuestionOutcome::Answered {
        values: BTreeMap::from([("token".into(), FormValue::Hidden)]),
    }
}

/// A text field `key` of `format`, optional, with no bounds.
fn text_field(key: &str, format: Option<TextFormat>) -> Field {
    Field {
        key: key.into(),
        title: None,
        description: None,
        required: false,
        secret: false,
        kind: FieldKind::Text {
            format,
            min_length: None,
            max_length: None,
            pattern: None,
            default: None,
        },
    }
}

fn form_choice(value: &str, title: &str, preview: Option<&str>) -> Choice {
    Choice {
        value: value.into(),
        title: title.into(),
        description: Some(format!("Use {title}")),
        preview: preview.map(Into::into),
    }
}

/// A question with a field of every kind and its bounds, an "Other" answer
/// on each select and previews, standing in for `call`, with `outcome`.
fn question(call: Option<&str>, outcome: Option<QuestionOutcome>) -> Entry {
    Entry::Question {
        call: call.map(Into::into),
        message: "How should the project be set up?".into(),
        form: Form {
            title: Some("Project setup".into()),
            description: Some("Brindle asks for Claude".into()),
            fields: vec![
                Field {
                    key: "email".into(),
                    title: Some("Email".into()),
                    description: Some("Where to send the report".into()),
                    required: true,
                    secret: false,
                    kind: FieldKind::Text {
                        format: Some(TextFormat::Email),
                        min_length: Some(3),
                        max_length: Some(254),
                        pattern: Some("^[a-z]".into()),
                        default: Some("ada@example.com".into()),
                    },
                },
                Field {
                    key: "ratio".into(),
                    title: None,
                    description: None,
                    required: false,
                    secret: false,
                    kind: FieldKind::Number {
                        minimum: serde_json::Number::from_f64(-0.5),
                        maximum: Some(serde_json::Number::from(100)),
                        default: serde_json::Number::from_f64(0.25),
                    },
                },
                Field {
                    key: "workers".into(),
                    title: Some("Workers".into()),
                    description: None,
                    required: false,
                    secret: false,
                    kind: FieldKind::Integer {
                        minimum: Some(1),
                        maximum: Some(10),
                        default: Some(4),
                    },
                },
                Field {
                    key: "tests".into(),
                    title: Some("Write tests".into()),
                    description: None,
                    required: false,
                    secret: false,
                    kind: FieldKind::Boolean { default: Some(true) },
                },
                Field {
                    key: "question_0".into(),
                    title: Some("Database".into()),
                    description: None,
                    required: true,
                    secret: false,
                    kind: FieldKind::Single {
                        choices: vec![
                            form_choice("PostgreSQL", "PostgreSQL", Some("```sql\nselect 1;\n```")),
                            form_choice("SQLite", "SQLite", None),
                        ],
                        default: Some("SQLite".into()),
                        other: Some(OtherAnswer {
                            key: "question_0_custom".into(),
                            title: "Other".into(),
                            description: Some("Type another answer".into()),
                        }),
                    },
                },
                Field {
                    key: "question_1".into(),
                    title: Some("Features".into()),
                    description: None,
                    required: false,
                    secret: false,
                    kind: FieldKind::Multi {
                        choices: vec![
                            form_choice("auth", "Auth", None),
                            form_choice("billing", "Billing", Some("**Stripe**")),
                        ],
                        min_items: Some(1),
                        max_items: Some(2),
                        default: vec!["auth".into()],
                        other: Some(OtherAnswer {
                            key: "question_1_custom".into(),
                            title: "Other".into(),
                            description: None,
                        }),
                    },
                },
            ],
        },
        outcome,
    }
}

/// An answer to [`question`]'s form with a value of every kind.
fn question_answer() -> QuestionOutcome {
    QuestionOutcome::Answered {
        values: BTreeMap::from([
            ("email".into(), FormValue::Text("ada@example.com".into())),
            ("ratio".into(), FormValue::Number(serde_json::Number::from_f64(0.75).unwrap())),
            ("workers".into(), FormValue::Integer(8)),
            ("tests".into(), FormValue::Boolean(false)),
            ("question_0_custom".into(), FormValue::Text("Redis".into())),
            ("question_1".into(), FormValue::Many(vec!["billing".into(), "auth".into()])),
        ]),
    }
}

/// A failure record with a title and no details, reason or actions.
fn failure(incident: &str, revision: u64, category: FailureCategory, severity: Severity) -> Failure {
    Failure {
        incident: incident.into(),
        revision,
        category,
        severity,
        title: format!("Retrying Claude, attempt {revision} of 10."),
        details: None,
        reason: None,
        actions: Vec::new(),
    }
}

/// A tool entry with `hint`.
/// A permission request no one has answered, about call `toolu_1`.
fn asked_permission() -> Entry {
    Entry::Permission {
        call: Some("toolu_1".into()),
        title: "npm test".into(),
        description: None,
        asks: None,
        options: vec![PermissionOption {
            id: "allow".into(),
            name: "Allow once".into(),
            kind: PermissionKind::AllowOnce,
            cut: false,
        }],
        outcome: None,
    }
}

/// A record from before `agents-breadcrumb-menus` said whether its log was
/// kept: an older checkpoint's still reads, as the same record.
#[test]
fn a_subagents_record_with_the_log_field_it_had_decodes_the_same() {
    let event = child_ended(ChildEnd::Completed);
    for log in ["kept", "dropped"] {
        let mut value = event.to_value();
        value["child"]["log"] = json!(log);
        assert_eq!(Event::from_value(&value), Ok(event.clone()), "{log}");
    }
}

/// `agents-messaged-line-from-call`, review N3: a message entry as the build
/// before it wrote one (#357's fixtures, byte for byte), with a `name` and
/// the `call` that sent it, is the same entry without them. Checkpoints hold
/// such entries, so these must go on reading.
#[test]
fn a_message_entry_with_the_name_and_call_it_had_decodes_the_same() {
    let call = r#"{"entry":{"call":7,"name":"List files in directory","task":"Now count them","thread":1,"type":"subagent_message"},"event":"added","id":9}"#;
    let bare = r#"{"entry":{"name":"List files in directory","thread":1,"type":"subagent_message"},"event":"added","id":9}"#;
    for (old, task) in [(call, Some("Now count them")), (bare, None)] {
        let value: Value = serde_json::from_str(old).expect("JSON");
        assert_eq!(Event::from_value(&value), Ok(added(9, messaged(task))), "{old}");
    }
}

/// A subagent `thread` started by the main conversation, unlinked.
fn child_of(thread: u32, state: ChildState) -> Child {
    Child {
        thread: ThreadId(thread),
        parent: None,
        name: "Explore".into(),
        task: "List the files here and report their names.".into(),
        call: None,
        state,
    }
}

/// Subagent 3 ended so.
fn child_ended(end: ChildEnd) -> Event {
    Event::Child {
        child: child_of(3, ChildState::Ended { end }),
    }
}

/// A task of the main conversation with only its required fields.
fn task_of(id: &str, kind: TaskKind, state: TaskState) -> BackgroundTask {
    BackgroundTask {
        id: id.into(),
        thread: None,
        name: "Claude is working".into(),
        kind,
        description: None,
        summary: None,
        output: None,
        call: None,
        state,
        stoppable: false,
    }
}

/// A goal with no counts and no actions.
fn goal_of(status: GoalStatus) -> Goal {
    Goal {
        objective: "Make notes.txt list three fruits".into(),
        status,
        tokens: None,
        budget: None,
        seconds: None,
        actions: Vec::new(),
    }
}

fn hinted(mut entry: Entry, hint: ToolHint) -> Entry {
    if let Entry::Tool { hint: own, .. } = &mut entry {
        *own = Some(hint);
    }
    entry
}

/// A mode choice of `kind`.
fn mode_choice(value: &str, name: &str, kind: ModeKind) -> OptionChoice {
    OptionChoice {
        mode: Some(kind),
        ..choice(value, name, None)
    }
}

fn plan_item(text: &str, status: ItemStatus, priority: Priority) -> PlanItem {
    PlanItem {
        text: text.into(),
        status,
        priority,
    }
}

fn choice(value: &str, name: &str, group: Option<&str>) -> OptionChoice {
    OptionChoice {
        value: value.into(),
        name: name.into(),
        description: (value == "plan").then(|| "Plans before it edits".into()),
        group: group.map(Into::into),
        efforts: None,
        mode: None,
    }
}

fn select_option(
    id: &str,
    name: &str,
    category: OptionCategory,
    current: &str,
    choices: Vec<OptionChoice>,
) -> SessionOption {
    SessionOption {
        id: id.into(),
        name: name.into(),
        description: (id == "mode").then(|| "What the agent may do unasked".into()),
        category,
        kind: OptionControl::Select {
            current: current.into(),
            choices,
        },
        default: None,
        recommended: None,
    }
}

fn conversation_of(id: &str, continuation: Continuation) -> Conversation {
    Conversation {
        id: id.into(),
        cwd: "/home/u/src".into(),
        continuation,
        title: None,
        usage: None,
        retitle: false,
        fork: false,
        details: Default::default(),
    }
}

fn conversation(id: &str, continuation: Continuation) -> Event {
    Event::Conversation {
        conversation: conversation_of(id, continuation),
    }
}

fn titled(id: &str, continuation: Continuation, title: &str) -> Event {
    Event::Conversation {
        conversation: Conversation {
            title: Some(title.into()),
            ..conversation_of(id, continuation)
        },
    }
}

// The fixture files.

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v4")
        .join(format!("{name}.json"))
}

/// Compact JSON with every object's keys sorted, then a newline.
fn canonical(value: &Value) -> String {
    fn write(value: &Value, out: &mut String) {
        match value {
            Value::Object(object) => {
                let mut keys: Vec<&String> = object.keys().collect();
                keys.sort();
                out.push('{');
                for (index, key) in keys.into_iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    out.push_str(&Value::String(key.clone()).to_string());
                    out.push(':');
                    write(&object[key], out);
                }
                out.push('}');
            }
            Value::Array(items) => {
                out.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    write(item, out);
                }
                out.push(']');
            }
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
                out.push_str(&value.to_string())
            }
        }
    }
    let mut out = String::new();
    write(value, &mut out);
    out.push('\n');
    out
}

static REGENERATE: Once = Once::new();

const FROZEN: &str = "shipped fixtures are frozen (process R5): add a new fixture instead, \
     or, if this fixture never shipped, delete it and regenerate with BRINDLE_REGEN_FIXTURES=1";

/// Every fixture with its file's text. With `BRINDLE_REGEN_FIXTURES=1`, the
/// files that don't exist yet are written first; an existing one is never
/// rewritten.
fn read_fixtures() -> Vec<(&'static str, Event, String)> {
    let fixtures = fixtures();
    REGENERATE.call_once(|| {
        if std::env::var_os("BRINDLE_REGEN_FIXTURES").is_some_and(|v| v == "1") {
            for (name, event) in &fixtures {
                let path = fixture_path(name);
                if path.exists() {
                    continue;
                }
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, canonical(&event.to_value())).unwrap();
            }
        }
    });
    fixtures
        .into_iter()
        .map(|(name, event)| {
            let path = fixture_path(name);
            let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
                panic!(
                    "{}: {e}; regenerate with BRINDLE_REGEN_FIXTURES=1",
                    path.display()
                )
            });
            (name, event, text)
        })
        .collect()
}

#[test]
fn fixture_names_are_unique() {
    let names: Vec<&str> = fixtures().iter().map(|(name, _)| *name).collect();
    let unique: BTreeSet<&str> = names.iter().copied().collect();
    assert_eq!(unique.len(), names.len(), "a fixture name repeats");
}

#[test]
fn fixtures_decode_to_their_events() {
    for (name, event, text) in read_fixtures() {
        let value: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(Event::from_value(&value), Ok(event), "{name}");
    }
}

#[test]
fn encoding_the_events_reproduces_the_fixtures() {
    for (name, event, text) in read_fixtures() {
        assert_eq!(
            canonical(&event.to_value()),
            text,
            "{name}: the encoding changed; {FROZEN}"
        );
    }
}

/// `Event::encoded_len` equals `serde_json::to_vec(event).len()` for every
/// fixture event (OpenSpec change `agents-event-bounds`; random events are
/// `lib.rs`'s unit test).
#[test]
fn the_encoded_length_of_every_fixture_event_is_its_encodings() {
    for (name, event, _) in read_fixtures() {
        assert_eq!(
            event.encoded_len(),
            serde_json::to_vec(&event).unwrap().len(),
            "{name}"
        );
    }
}

#[test]
fn every_form_appears_in_a_fixture() {
    let seen: BTreeSet<&str> = fixtures()
        .iter()
        .flat_map(|(_, event)| forms(event))
        .collect();
    let missing: Vec<&str> = expected_forms()
        .into_iter()
        .filter(|form| !seen.contains(form))
        .collect();
    assert!(missing.is_empty(), "no fixture has {}", missing.join(", "));
}

/// The fields whose objects are maps, every key data rather than a field
/// name: a key added there is an entry, not an unknown field.
const MAP_FIELDS: [&str; 1] = ["env"];

/// The fields of a conversation's `details` that hold what the agent sent
/// as it sent it (`agents-session-info` decision 14), or what the server
/// read beside the agent as it read it (`files`, `agents-usage-codex`):
/// raw JSON, every key and string the agent's, so neither a field nor an
/// enum value.
const RAW_FIELDS: [&str; 3] = ["info", "usage", "files"];

/// The objects of a conversation's quota (`agents-quota-status` decision
/// 3), under their parent's key: each one's `extra` holds the agent's keys
/// as it sent them, raw JSON as `RAW_FIELDS` are.
const QUOTA_PARENTS: [&str; 3] = ["quota", "pools", "meters"];

/// Whether `key` in an object under `parent` is a map or raw JSON: also an
/// answered question's `values` (`agents-form-elicitation`), every key a
/// field's.
fn opaque(parent: &str, key: &str) -> bool {
    MAP_FIELDS.contains(&key)
        || (parent == "details" && RAW_FIELDS.contains(&key))
        || (QUOTA_PARENTS.contains(&parent) && key == "extra")
        || (parent == "outcome" && key == "values")
}

/// `value` with a field it doesn't know added to every object in it but
/// the maps ([`MAP_FIELDS`]) and the raw values ([`RAW_FIELDS`]).
fn with_unknown_fields(value: &Value) -> Value {
    with_unknown_fields_in("", value)
}

fn with_unknown_fields_in(parent: &str, value: &Value) -> Value {
    match value {
        Value::Object(object) => {
            let mut object: serde_json::Map<String, Value> = object
                .iter()
                .map(|(key, inner)| {
                    let inner = if opaque(parent, key) {
                        inner.clone()
                    } else {
                        with_unknown_fields_in(key, inner)
                    };
                    (key.clone(), inner)
                })
                .collect();
            object.insert(
                "zz_later".into(),
                serde_json::json!({"added": [1, null], "in": "v4"}),
            );
            Value::Object(object)
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| with_unknown_fields_in(parent, item))
                .collect(),
        ),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => value.clone(),
    }
}

#[test]
fn an_unknown_field_anywhere_is_ignored() {
    for (name, event, text) in read_fixtures() {
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            Event::from_value(&with_unknown_fields(&value)),
            Ok(event),
            "{name}"
        );
    }
}

/// `agents-quota-status` decisions 3 and 5: a conversation from before the
/// quota decodes with none, and a failed turn's limit is a field a reader
/// that ignores it reads past, the turn failed with the agent's words.
#[test]
fn a_quota_and_a_turns_limit_are_optional() {
    let old = json!({"event": "conversation", "conversation": {"id": "s1", "cwd": "/home/u/src", "continuation": "load"}});
    let Ok(Event::Conversation { conversation }) = Event::from_value(&old) else { panic!("{old}") };
    assert_eq!(conversation.details.quota, None);
    let failed = json!({"event": "turn", "state": {"turn": "failed", "message": "Quota exceeded"}});
    assert_eq!(Event::from_value(&failed), Ok(turn(TurnState::failed("Quota exceeded"))));
    let limited = json!({"event": "turn", "state": {"turn": "failed", "message": "Quota exceeded", "limit": {}}});
    assert_eq!(
        Event::from_value(&limited),
        Ok(turn(TurnState::Failed { message: "Quota exceeded".into(), limit: Some(LimitHit::default()) }))
    );
    // A protocol 4 reader before the field sees the same turn: what it
    // decodes, less `limit`, is the plain failed turn.
    let mut stripped = limited.clone();
    stripped["state"].as_object_mut().unwrap().remove("limit");
    assert_eq!(Event::from_value(&stripped), Ok(turn(TurnState::failed("Quota exceeded"))));
}

/// `agents-billing-plan` decisions 1 and 6: a conversation from before the
/// login and the total decodes with neither, and one with neither encodes
/// as before.
#[test]
fn a_login_and_a_total_are_optional() {
    let old = json!({"event": "conversation", "conversation": {"id": "s1", "cwd": "/home/u/src", "continuation": "load"}});
    let Ok(event) = Event::from_value(&old) else { panic!("{old}") };
    let Event::Conversation { conversation } = &event else { panic!("{event:?}") };
    assert_eq!((&conversation.details.login, conversation.details.spent.len()), (&None, 0));
    assert_eq!(event.to_value(), old);
}

#[test]
fn a_conversation_with_a_field_it_doesnt_know_decodes_the_same() {
    let value = serde_json::json!({
        "event": "conversation",
        "zz_later": 1,
        "conversation": {"id": "s1", "cwd": "/home/u/src", "continuation": "load", "replay_from": "x"},
    });
    assert_eq!(
        Event::from_value(&value),
        Ok(conversation("s1", Continuation::Load))
    );
    // A conversation without its continuation is no conversation.
    let missing = serde_json::json!({
        "event": "conversation",
        "conversation": {"id": "s1", "cwd": "/home/u/src"},
    });
    assert!(Event::from_value(&missing).is_err());
}

/// The fields whose strings are a closed enum's values: the tags and the
/// fieldless enums. Every other string is free text.
const ENUM_FIELDS: [&str; 25] = [
    // How a total was paid for (`agents-billing-plan`).
    "billing",
    "format",
    // The agent's own turn's state (`agents-form-elicitation`), a string;
    // every other event's `state` is an object.
    "state",
    "severity",
    "trigger",
    "mode",
    "priority",
    "category",
    "control",
    "item",
    "op",
    "exit",
    "event",
    "type",
    "turn",
    "agent",
    "stage",
    "slot",
    "hold",
    "reason",
    "outcome",
    "kind",
    "status",
    "level",
    "continuation",
];

/// The fields named as an enum field is whose strings are free text under
/// their parent: a failure's `reason` (`agents-air-extensions` decision 7),
/// the agent's own words, in an added entry and in a revision.
const FREE_TEXT_FIELDS: [(&str, &str); 5] = [
    // A login's kind is an open value too (`agents-billing-plan` decision
    // 1).
    ("login", "kind"),
    ("entry", "reason"),
    ("failure", "reason"),
    // A quota's pool state and meter status are open values
    // (`agents-quota-status` decision 3): one this build doesn't know
    // decodes as `Other` and prints as sent.
    ("pools", "state"),
    ("meters", "status"),
];

/// Each copy of `value` with one enum-valued string replaced by `unknown`,
/// none inside raw values ([`RAW_FIELDS`]).
fn with_one_unknown_value(value: &Value, unknown: &str) -> Vec<Value> {
    with_one_unknown_value_in("", value, unknown)
}

fn with_one_unknown_value_in(parent: &str, value: &Value, unknown: &str) -> Vec<Value> {
    let mut copies = Vec::new();
    match value {
        Value::Object(object) => {
            for (key, inner) in object {
                if parent == "details" && RAW_FIELDS.contains(&key.as_str()) {
                    continue;
                }
                if ENUM_FIELDS.contains(&key.as_str())
                    && inner.is_string()
                    && !FREE_TEXT_FIELDS.contains(&(parent, key.as_str()))
                {
                    let mut copy = object.clone();
                    copy.insert(key.clone(), Value::String(unknown.into()));
                    copies.push(Value::Object(copy));
                }
                for changed in with_one_unknown_value_in(key, inner, unknown) {
                    let mut copy = object.clone();
                    copy.insert(key.clone(), changed);
                    copies.push(Value::Object(copy));
                }
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                for changed in with_one_unknown_value_in(parent, item, unknown) {
                    let mut copy = items.clone();
                    copy[index] = changed;
                    copies.push(Value::Array(copy));
                }
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
    copies
}

#[test]
fn an_unknown_kind_or_value_is_a_decode_error() {
    let mut tried = 0usize;
    for (name, _, text) in read_fixtures() {
        let value: Value = serde_json::from_str(&text).unwrap();
        for unknown in ["zz_later", "", "Added", "end-turn"] {
            for changed in with_one_unknown_value(&value, unknown) {
                assert!(
                    Event::from_value(&changed).is_err(),
                    "{name}: {changed} decoded"
                );
                tried += 1;
            }
        }
    }
    // Every enum the fixtures hold was tried, the event kinds included.
    assert!(tried > 4 * fixtures().len(), "only {tried} values tried");
    assert!(
        Event::from_value(&serde_json::json!({"event": "later", "id": 1})).is_err(),
        "an unknown event kind"
    );
}

/// The `TRANSCRIPT` frames (core to client, type 42) of
/// `brindle-remote-protocol`'s fixtures: their session and events, in order.
/// That crate carries the events without reading them, so this is where the
/// two crates' fixtures are checked to agree.
/// A frame of remote-protocol's fixtures that carries transcript events:
/// a `TRANSCRIPT`'s, or an `AGENT_PAGE`'s with its `last.more` when it is a
/// fetch's last frame.
enum Carried {
    Live(Vec<Value>),
    Page(Vec<Value>, Option<bool>),
}

/// A frame's log: its session, and its thread when it names one
/// (`agents-air-background-work`): each thread has its own log.
type LogKey = (u32, Option<u32>);

fn protocol_transcripts() -> Vec<(String, LogKey, Carried)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../remote-protocol/tests/fixtures");
    let mut found = Vec::new();
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "hex"))
        .collect();
    files.sort();
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        for line in std::fs::read_to_string(&path).unwrap().lines() {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let ["core", kind @ ("2a" | "2b"), _, payload] = fields[..] else {
                continue;
            };
            let bytes: Vec<u8> = (0..payload.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&payload[i..i + 2], 16).unwrap())
                .collect();
            let message: Value = serde_json::from_slice(&bytes).unwrap();
            let session = (
                message["session"].as_u64().unwrap() as u32,
                message["thread"].as_u64().map(|thread| thread as u32),
            );
            let events = message["events"].as_array().unwrap().clone();
            let carried = match kind {
                "2a" => Carried::Live(events),
                _ => Carried::Page(events, message["last"]["more"].as_bool()),
            };
            found.push((name.clone(), session, carried));
        }
    }
    found
}

/// Every `TRANSCRIPT` in remote-protocol's fixtures folds onto its
/// session's log, and every fetch's `AGENT_PAGE`s fold in front of it
/// (`Transcript::prepend`) at their last frame.
#[test]
fn the_protocols_transcript_fixtures_carry_v4_events_that_fold() {
    let mut logs: BTreeMap<(String, LogKey), brindle_transcript::Transcript> = BTreeMap::new();
    let mut pages: BTreeMap<(String, LogKey), Vec<Event>> = BTreeMap::new();
    let mut events = 0usize;
    let mut prepended = 0usize;
    for (fixture, session, carried) in protocol_transcripts() {
        let key = (fixture.clone(), session);
        let decode = |value: &Value| {
            Event::from_value(value).unwrap_or_else(|e| panic!("{fixture}: {value}: {e}"))
        };
        match carried {
            Carried::Live(values) => {
                let log = logs.entry(key).or_default();
                for value in values {
                    let event = decode(&value);
                    log.apply(&event)
                        .unwrap_or_else(|e| panic!("{fixture}: {event:?}: {e}"));
                    events += 1;
                }
            }
            Carried::Page(values, last) => {
                let buffered = pages.entry(key.clone()).or_default();
                buffered.extend(values.iter().map(decode));
                if let Some(more) = last {
                    let page = pages.remove(&key).unwrap_or_default();
                    // A watch's first page of a subagent thread is its
                    // newest, as an attach's (`agents-air-background-work`,
                    // decision 14): it starts the thread's copy.
                    if key.1.1.is_some() && !logs.contains_key(&key) {
                        let log = logs.entry(key).or_default();
                        for event in &page {
                            log.apply(event).unwrap_or_else(|e| panic!("{fixture}: {event:?}: {e}"));
                            events += 1;
                        }
                        continue;
                    }
                    logs.entry(key)
                        .or_default()
                        .prepend(&page, more)
                        .unwrap_or_else(|e| panic!("{fixture}: a page: {e}"));
                    prepended += 1;
                }
            }
        }
    }
    assert!(
        events > 0,
        "no TRANSCRIPT frame in remote-protocol's fixtures"
    );
    assert!(prepended > 0, "no fetch's page in remote-protocol's fixtures");
}

/// A start's stage that no release knows is a decode error, never a panic
/// (`railway R5`), and the launching form is the old unit one byte for byte
/// (OpenSpec change `agents-fast-start`, decision 3).
#[test]
fn a_start_stage_round_trips_and_an_unknown_one_is_refused() {
    let launching = serde_json::to_value(AgentState::starting()).unwrap();
    assert_eq!(launching, json!({"agent": "starting"}));
    for stage in [StartStage::Launching, StartStage::Opening, StartStage::Continuing, StartStage::Applying] {
        let state = AgentState::starting_in(stage);
        let back: AgentState = serde_json::from_value(serde_json::to_value(&state).unwrap()).unwrap();
        assert_eq!(back, state);
    }
    assert!(serde_json::from_value::<AgentState>(json!({"agent": "starting", "stage": "later"})).is_err());
}

/// An older client's `Starting` is a unit variant: it still reads a stage
/// it doesn't know as a start, since serde ignores the extra key.
#[test]
fn an_older_unit_starting_reads_a_staged_one_as_starting() {
    #[derive(Debug, PartialEq, serde::Deserialize)]
    #[serde(tag = "agent", rename_all = "snake_case")]
    enum Old {
        Starting,
    }
    let old: Old = serde_json::from_value(json!({"agent": "starting", "stage": "opening"})).unwrap();
    assert_eq!(old, Old::Starting);
}
