//! Helpers the transcript's unit tests share.

use std::collections::BTreeMap;

use crate::*;

pub(crate) fn added(id: u64, entry: Entry) -> Event {
    Event::Added {
        id: EntryId(id),
        entry,
    }
}

pub(crate) fn agent(text: &str) -> Entry {
    Entry::agent(text)
}

pub(crate) fn tool(call: &str) -> Entry {
    Entry::tool(
        call.into(),
        "Read notes.md".into(),
        ToolKind::Read,
        ToolStatus::Pending,
    )
}

/// A `ToolChanged` of the title, kind and status alone.
pub(crate) fn changed(
    id: u64,
    title: Option<&str>,
    kind: Option<ToolKind>,
    status: Option<ToolStatus>,
) -> Event {
    Event::ToolChanged {
        id: EntryId(id),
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

pub(crate) fn permission() -> Entry {
    Entry::Permission {
        call: Some("call_1".into()),
        title: "Write notes.md".into(),
        description: None,
        asks: None,
        options: vec![
            PermissionOption {
                id: "allow-once".into(),
                name: "Allow".into(),
                kind: PermissionKind::AllowOnce,
                cut: false,
            },
            PermissionOption {
                id: "reject-once".into(),
                name: "Reject".into(),
                kind: PermissionKind::RejectOnce,
                cut: false,
            },
        ],
        outcome: None,
    }
}

fn choice(value: &str, title: &str, preview: Option<&str>) -> Choice {
    Choice {
        value: value.into(),
        title: title.into(),
        description: Some(format!("{title}, described")),
        preview: preview.map(Into::into),
    }
}

/// A form with a field of every kind and every bound, an "Other" answer
/// on each select, and previews (OpenSpec change `agents-form-elicitation`).
pub(crate) fn form_of_every_kind() -> Form {
    let field = |key: &str, required: bool, kind: FieldKind| Field {
        key: key.into(),
        title: Some(format!("The {key}")),
        description: None,
        required,
        secret: false,
        kind,
    };
    Form {
        title: Some("Set up".into()),
        description: Some("A few questions".into()),
        fields: vec![
            field(
                "email",
                true,
                FieldKind::Text {
                    format: Some(TextFormat::Email),
                    min_length: Some(3),
                    max_length: Some(64),
                    pattern: Some("^[a-z]".into()),
                    default: Some("ada@example.com".into()),
                },
            ),
            field(
                "ratio",
                false,
                FieldKind::Number {
                    minimum: serde_json::Number::from_f64(-0.5),
                    maximum: Some(serde_json::Number::from(u64::MAX)),
                    default: serde_json::Number::from_f64(0.25),
                },
            ),
            field(
                "count",
                false,
                FieldKind::Integer {
                    minimum: Some(i64::MIN),
                    maximum: Some(10),
                    default: Some(-3),
                },
            ),
            field("confirm", false, FieldKind::Boolean { default: Some(true) }),
            field(
                "db",
                true,
                FieldKind::Single {
                    choices: vec![
                        choice("pg", "PostgreSQL", Some("```sql\nselect 1;\n```")),
                        choice("lite", "SQLite", None),
                    ],
                    default: Some("pg".into()),
                    other: Some(OtherAnswer {
                        key: "db_custom".into(),
                        title: "Other".into(),
                        description: Some("Name it".into()),
                    }),
                },
            ),
            field(
                "tags",
                false,
                FieldKind::Multi {
                    choices: vec![choice("a", "Alpha", None), choice("b", "Beta", Some("**b**"))],
                    min_items: Some(1),
                    max_items: Some(2),
                    default: vec!["a".into()],
                    other: None,
                },
            ),
        ],
    }
}

/// A waiting question with a field of every kind, standing in for `call`.
pub(crate) fn question(call: Option<&str>) -> Entry {
    Entry::Question {
        call: call.map(Into::into),
        message: "Which database?".into(),
        form: form_of_every_kind(),
        outcome: None,
    }
}

/// An answer to [`form_of_every_kind`] with a value of every kind.
pub(crate) fn answered() -> QuestionOutcome {
    QuestionOutcome::Answered {
        values: BTreeMap::from([
            ("email".into(), FormValue::Text("ada@example.com".into())),
            ("ratio".into(), FormValue::Number(serde_json::Number::from_f64(1.5e300).unwrap_or(0.into()))),
            ("count".into(), FormValue::Integer(i64::MIN)),
            ("confirm".into(), FormValue::Boolean(false)),
            ("db_custom".into(), FormValue::Text("Redis".into())),
            ("tags".into(), FormValue::Many(vec!["b".into(), "a".into()])),
        ]),
    }
}

pub(crate) fn fold(events: &[Event]) -> Result<Transcript, FoldError> {
    let mut transcript = Transcript::new();
    for event in events {
        transcript.apply(event)?;
    }
    Ok(transcript)
}

pub(crate) fn conversation(id: &str, continuation: Continuation) -> Conversation {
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

pub(crate) fn with(agent: AgentState, turn: TurnState) -> Transcript {
    fold(&[Event::Agent { state: agent }, Event::Turn { state: turn }]).unwrap()
}

pub(crate) fn ready() -> AgentState {
    AgentState::Ready {
        name: Some("fake".into()),
        version: None,
        steering: false,
    }
}

pub(crate) fn ended(stop: StopReason) -> TurnState {
    TurnState::Ended { stop }
}

pub(crate) fn agent_method(id: &str, name: &str) -> LoginMethod {
    LoginMethod {
        id: id.into(),
        name: name.into(),
        description: None,
        kind: LoginKind::Agent,
    }
}

pub(crate) fn terminal_method() -> LoginMethod {
    LoginMethod {
        id: "cli-login".into(),
        name: "Log in from the terminal".into(),
        description: Some("Paste a code".into()),
        kind: LoginKind::Terminal {
            args: vec!["login".into()],
            env: BTreeMap::from([("LOGIN_MODE".into(), "device".into())]),
        },
    }
}

// Paging (OpenSpec change `agents-log-paging`, design decisions 3, 4).

/// A log of `count` agent entries of about `size` bytes each, then a
/// ready agent.
pub(crate) fn long(count: u64, size: usize) -> Transcript {
    let mut events: Vec<Event> = (1..=count)
        .map(|id| added(id, agent(&"x".repeat(size))))
        .collect();
    events.push(Event::Agent { state: ready() });
    fold(&events).unwrap()
}

pub(crate) fn window(from: u64, earlier: u64) -> Event {
    Event::Window {
        from: EntryId(from),
        earlier,
    }
}

pub(crate) fn appended(id: u64, text: &str) -> Event {
    Event::Appended {
        id: EntryId(id),
        text: text.into(),
    }
}

/// A copy paged from entry 5 of `long(8, 10)`.
pub(crate) fn paged() -> Transcript {
    let server = long(8, 10);
    let copy = fold(&server.replay_from(4)).unwrap();
    assert_eq!(
        copy.window(),
        Some(Window {
            from: EntryId(5),
            earlier: 4
        })
    );
    copy
}

// Tool content (OpenSpec change `agents-tool-content`).

pub(crate) fn text_item(text: &str) -> ToolItem {
    ToolItem::Text {
        text: text.into(),
        cut: false,
    }
}

pub(crate) fn output_item(command: Option<&str>) -> ToolItem {
    ToolItem::Output(Output {
        command: command.map(Into::into),
        ..Output::default()
    })
}

pub(crate) fn diff_item() -> ToolItem {
    ToolItem::Diff(FileChange {
        op: FileOp::Modify,
        path: "/p/main.rs".into(),
        hunks: vec![Hunk {
            old_start: 10,
            new_start: 10,
            lines: vec![
                DiffLine::Context("fn main() {".into()),
                DiffLine::Removed("    old();".into()),
                DiffLine::Added("    new();".into()),
            ],
        }],
        omitted: 0,
    })
}

/// `tool(call)` with this content and raw input.
pub(crate) fn tool_with(call: &str, items: Vec<ToolItem>, raw_input: Option<&str>) -> Entry {
    let mut entry = tool(call);
    if let Entry::Tool { content, input, .. } = &mut entry {
        *content = items;
        *input = raw_input.map(Into::into);
    }
    entry
}

pub(crate) fn items(id: u64, from: u32, items: Vec<ToolItem>) -> Event {
    Event::ToolItems {
        id: EntryId(id),
        from,
        items,
    }
}

pub(crate) fn output(id: u64, item: u32, text: &str, exit: Option<Exit>) -> Event {
    Event::ToolOutput {
        id: EntryId(id),
        item,
        text: text.into(),
        exit,
    }
}

pub(crate) fn content_of(transcript: &Transcript, id: u64) -> Vec<ToolItem> {
    match transcript.entry(EntryId(id)) {
        Some(Entry::Tool { content, .. }) => content.clone(),
        other => panic!("entry {id} is {other:?}"),
    }
}

/// The log's measure computed afresh: each entry's encoding and its
/// framing.
pub(crate) fn measured(transcript: &Transcript) -> usize {
    transcript
        .entries()
        .map(|(_, entry)| serde_json::to_vec(entry).unwrap().len() + ENTRY_FRAMING)
        .sum()
}

pub(crate) fn compact() -> SlashCommand {
    SlashCommand {
        name: "compact".into(),
        description: "Free up context".into(),
        hint: Some("<instructions>".into()),
        skill: None,
        sets: None,
        prefix: false,
    }
}

pub(crate) fn mode_option(current: &str) -> SessionOption {
    SessionOption {
        id: "mode".into(),
        name: "Mode".into(),
        description: None,
        category: OptionCategory::Mode,
        kind: OptionControl::Select {
            current: current.into(),
            choices: vec![
                OptionChoice {
                    value: "ask".into(),
                    name: "Ask".into(),
                    description: Some("Asks first".into()),
                    group: None,
                    efforts: None,
                    mode: None,
                },
                OptionChoice {
                    value: "code".into(),
                    name: "Code".into(),
                    description: None,
                    group: Some("Edits".into()),
                    efforts: None,
                    mode: None,
                },
            ],
        },
        default: None,
        recommended: None,
    }
}

pub(crate) fn fast_option() -> SessionOption {
    SessionOption {
        id: "fast".into(),
        name: "Fast mode".into(),
        description: Some("Speed".into()),
        category: OptionCategory::Other {
            name: "speed".into(),
        },
        kind: OptionControl::Toggle { on: false },
        default: None,
        recommended: None,
    }
}

/// A checklist plan `id` of `(text, status)` items, each of medium
/// priority.
pub(crate) fn checklist(id: &str, items: &[(&str, ItemStatus)]) -> Plan {
    Plan {
        id: id.into(),
        body: PlanBody::Items {
            items: items
                .iter()
                .map(|(text, status)| PlanItem {
                    text: (*text).into(),
                    status: status.clone(),
                    priority: Priority::Medium,
                })
                .collect(),
            omitted: 0,
        },
    }
}

/// A Markdown plan `id` of `text`, at `path`.
pub(crate) fn markdown_plan(id: &str, text: &str, path: Option<&str>) -> Plan {
    Plan {
        id: id.into(),
        body: PlanBody::Markdown {
            text: text.into(),
            path: path.map(Into::into),
            cut: false,
        },
    }
}

pub(crate) fn lines_diff(lines: &[&str], hunks: usize) -> ToolItem {
    ToolItem::Diff(FileChange {
        op: FileOp::Move { from: "/a".into() },
        path: "/b/c".into(),
        hunks: (0..hunks)
            .map(|n| Hunk {
                old_start: 1 + n as u32 * 100,
                new_start: 1 + n as u32 * 100,
                lines: lines.iter().map(|line| DiffLine::Added((*line).into())).collect(),
            })
            .collect(),
        omitted: 0,
    })
}
