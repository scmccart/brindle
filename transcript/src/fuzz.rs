//! A dependency-free fuzz test of the decoder and the fold: a fixed-seed
//! xorshift generator feeds random and mutated JSON to [`Event::from_value`]
//! and random events, valid or not, to [`Transcript::apply`]. Neither may
//! panic, and a refused event leaves the log as it was. It also builds the
//! random valid logs `lib.rs`'s replay property runs over.

use serde_json::{Value, json};

use crate::*;

pub(crate) struct XorShift(u64);

impl XorShift {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub(crate) fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn chance(&mut self, one_in: usize) -> bool {
        self.below(one_in) == 0
    }
}

/// Characters that stress the encoding: quotes, escapes, control
/// characters, multibyte text.
const CHARS: &[char] = &[
    'a', 'z', ' ', '"', '\\', '\n', '\t', '\r', '\u{1}', '\u{7f}', 'é', '€', '🦀', '\u{fffd}',
];

fn text(rng: &mut XorShift) -> String {
    // Now and then past a chunk, so replays split it.
    let len = if rng.chance(40) {
        TEXT_CHUNK + rng.below(TEXT_CHUNK)
    } else {
        rng.below(12)
    };
    if len > 64 {
        let piece: String = (0..16).map(|_| CHARS[rng.below(CHARS.len())]).collect();
        return piece.repeat(len / piece.len().max(1) + 1);
    }
    (0..len).map(|_| CHARS[rng.below(CHARS.len())]).collect()
}

const TOOL_KINDS: [ToolKind; 10] = [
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
];
const TOOL_STATUSES: [ToolStatus; 4] = [
    ToolStatus::Pending,
    ToolStatus::InProgress,
    ToolStatus::Completed,
    ToolStatus::Failed,
];
const PERMISSION_KINDS: [PermissionKind; 4] = [
    PermissionKind::AllowOnce,
    PermissionKind::AllowAlways,
    PermissionKind::RejectOnce,
    PermissionKind::RejectAlways,
];
const NOTICE_LEVELS: [NoticeLevel; 3] =
    [NoticeLevel::Info, NoticeLevel::Warning, NoticeLevel::Error];

fn stop(rng: &mut XorShift) -> StopReason {
    match rng.below(6) {
        0 => StopReason::EndTurn,
        1 => StopReason::MaxTokens,
        2 => StopReason::MaxTurnRequests,
        3 => StopReason::Refusal,
        4 => StopReason::Cancelled,
        _ => StopReason::Other { name: text(rng) },
    }
}

fn outcome(rng: &mut XorShift) -> PermissionOutcome {
    if rng.chance(2) {
        PermissionOutcome::Cancelled
    } else {
        let option = text(rng);
        // From what was drawn, so the generator's stream stays as it was
        // (`agents-mcp-server`).
        match option.len() % 4 {
            1 => PermissionOutcome::AllowedByBrindle { option },
            2 => {
                let by = ruled_by(&option);
                PermissionOutcome::Ruled { option, by }
            }
            _ => PermissionOutcome::Selected { option },
        }
    }
}

/// What decided a request, from a text that was drawn: a rule, or for some
/// that allow up to 32 of them (`agents-rules-joined-commands`).
fn ruled_by(drawn: &str) -> RuledBy {
    let first = rule(drawn);
    let more = drawn.chars().count() as u32 % 8 * 5;
    let all = (0..=more).map(|at| RuleRef { number: first.number + at, ..first.clone() }).collect();
    AllowedParts::new(all).map_or(RuledBy::One(first), RuledBy::Parts)
}

/// A rule, from a text that was drawn (`agents-permission-rules`).
fn rule(drawn: &str) -> RuleRef {
    let odd = drawn.len() % 8 == 2;
    RuleRef {
        list: if odd { RuleList::Global } else { RuleList::Profile },
        number: drawn.len() as u32,
        name: odd.then(|| drawn.chars().take(80).collect()),
        decision: if odd { RuleDecision::Deny } else { RuleDecision::Allow },
    }
}

/// The state of a session's rules, or none.
fn rules(rng: &mut XorShift) -> Option<RulesState> {
    let lists = [RuleList::Global, RuleList::Profile];
    (!rng.chance(5)).then(|| RulesState {
        allow: rng.next() as u32,
        ask: rng.below(9) as u32,
        deny: rng.below(9) as u32,
        paused: rng.chance(2),
        broken: lists.into_iter().filter(|_| rng.chance(3)).collect(),
    })
}

/// What was found of a sent file (`agents-mcp-server`).
pub(crate) fn sent_state(rng: &mut XorShift) -> SentState {
    match rng.below(NotShown::ALL.len() + 3) {
        n if n < NotShown::ALL.len() => SentState::NotShown { why: NotShown::ALL[n] },
        _ => SentState::There {
            original: Original {
                path: rng.chance(2).then(|| short_text(rng)),
                bytes: rng.next(),
                modified: rng.chance(2).then(|| rng.next() as i64),
            },
            copy: sent_copy(rng),
        },
    }
}

/// What was kept of a sent file (`agents-sent-files`).
pub(crate) fn sent_copy(rng: &mut XorShift) -> SentCopy {
    let why = NotKept::ALL[rng.below(NotKept::ALL.len())];
    match StoreName::new(&format!("20261222-{:016x}", rng.next())) {
        Some(store) if !rng.chance(3) => SentCopy::Kept {
            store,
            id: SentId(rng.next()),
            // Some of these have no pixels, or too many, and so none.
            picture: Picture::new(ImageType::ALL[rng.below(4)], rng.below(10_000) as u32, rng.below(10_000) as u32),
        },
        _ => SentCopy::NotKept { why },
    }
}

/// An entry of the files `drawn` names, one a line, looked at or not.
fn sent(drawn: &str) -> Entry {
    let mut rng = XorShift::new(drawn.len() as u64);
    let given: Vec<&str> = drawn.lines().take(MAX_SENT_FILES).collect();
    let files = SentPath::all(&given).unwrap_or_else(|| vec![SentPath::new("/p/a.png")]);
    Entry::Sent {
        caption: sent_caption(drawn),
        files: if rng.chance(2) {
            SentFiles::Looking { files }
        } else {
            SentFiles::Looked { files: files.into_iter().map(|file| SentFile::new(file, sent_state(&mut rng))).collect() }
        },
    }
}

/// A subagent's start, or a message to one with or without a task, as
/// `drawn` says.
fn subagent(drawn: &str) -> Entry {
    let mut rng = XorShift::new(drawn.len() as u64);
    let thread = ThreadId(rng.below(4) as u32);
    if rng.chance(3) {
        return Entry::Subagent { thread };
    }
    Entry::SubagentMessage {
        thread,
        task: rng.chance(2).then(|| drawn.into()),
    }
}

/// The look that completes the newest entry still looking, when there is
/// one.
fn looked(ids: &[(EntryId, Entry)]) -> Option<Event> {
    ids.iter().rev().find_map(|(id, entry)| match entry {
        Entry::Sent { files: SentFiles::Looking { files }, .. } => {
            let mut rng = XorShift::new(id.0);
            Some(Event::SentLooked {
                id: *id,
                files: files.iter().map(|file| SentFile::new(file.clone(), sent_state(&mut rng))).collect(),
            })
        }
        _ => None,
    })
}

const TEXT_FORMATS: [TextFormat; 4] = [TextFormat::Email, TextFormat::Uri, TextFormat::Date, TextFormat::DateTime];

/// A number of any of serde_json's three kinds.
fn number(rng: &mut XorShift) -> serde_json::Number {
    match rng.below(3) {
        0 => serde_json::Number::from(rng.next()),
        1 => serde_json::Number::from(-(rng.below(1000) as i64)),
        _ => serde_json::Number::from_f64(rng.below(1000) as f64 / 7.0).unwrap_or_else(|| 0.into()),
    }
}

fn choices(rng: &mut XorShift) -> Vec<Choice> {
    (0..rng.below(4))
        .map(|_| Choice {
            value: short_text(rng),
            title: short_text(rng),
            description: rng.chance(3).then(|| short_text(rng)),
            preview: rng.chance(3).then(|| text(rng)),
        })
        .collect()
}

fn other_answer(rng: &mut XorShift) -> Option<OtherAnswer> {
    rng.chance(2).then(|| OtherAnswer {
        key: short_text(rng),
        title: short_text(rng),
        description: rng.chance(2).then(|| short_text(rng)),
    })
}

/// A field of any kind (OpenSpec change `agents-form-elicitation`), with
/// or without each bound; not necessarily one the core would show.
fn field_kind(rng: &mut XorShift) -> FieldKind {
    match rng.below(6) {
        0 => FieldKind::Text {
            format: rng.chance(2).then(|| TEXT_FORMATS[rng.below(TEXT_FORMATS.len())]),
            min_length: rng.chance(3).then(|| rng.below(10) as u32),
            max_length: rng.chance(3).then(|| rng.below(100) as u32),
            pattern: rng.chance(3).then(|| short_text(rng)),
            default: rng.chance(3).then(|| text(rng)),
        },
        1 => FieldKind::Number {
            minimum: rng.chance(2).then(|| number(rng)),
            maximum: rng.chance(2).then(|| number(rng)),
            default: rng.chance(2).then(|| number(rng)),
        },
        2 => FieldKind::Integer {
            minimum: rng.chance(2).then(|| -(rng.below(100) as i64)),
            maximum: rng.chance(2).then(|| rng.next() as i64),
            default: rng.chance(2).then(|| rng.below(100) as i64),
        },
        3 => FieldKind::Boolean {
            default: rng.chance(2).then(|| rng.chance(2)),
        },
        4 => FieldKind::Single {
            choices: choices(rng),
            default: rng.chance(3).then(|| short_text(rng)),
            other: other_answer(rng),
        },
        _ => FieldKind::Multi {
            choices: choices(rng),
            min_items: rng.chance(3).then(|| rng.below(3) as u32),
            max_items: rng.chance(3).then(|| rng.below(5) as u32),
            default: (0..rng.below(3)).map(|_| short_text(rng)).collect(),
            other: other_answer(rng),
        },
    }
}

pub(crate) fn form(rng: &mut XorShift) -> Form {
    Form {
        title: rng.chance(2).then(|| short_text(rng)),
        description: rng.chance(3).then(|| text(rng)),
        fields: (0..rng.below(5))
            .map(|_| Field {
                key: short_text(rng),
                title: rng.chance(2).then(|| short_text(rng)),
                description: rng.chance(3).then(|| short_text(rng)),
                required: rng.chance(2),
                secret: rng.chance(4),
                kind: field_kind(rng),
            })
            .collect(),
    }
}

fn form_value(rng: &mut XorShift) -> FormValue {
    match rng.below(6) {
        0 => FormValue::Text(text(rng)),
        1 => FormValue::Number(number(rng)),
        2 => FormValue::Integer(rng.next() as i64),
        3 => FormValue::Boolean(rng.chance(2)),
        4 => FormValue::Hidden,
        _ => FormValue::Many((0..rng.below(3)).map(|_| short_text(rng)).collect()),
    }
}

pub(crate) fn question_outcome(rng: &mut XorShift) -> QuestionOutcome {
    match rng.below(4) {
        0 => QuestionOutcome::Answered {
            values: (0..rng.below(4)).map(|_| (short_text(rng), form_value(rng))).collect(),
        },
        1 => QuestionOutcome::Skipped,
        2 => QuestionOutcome::Cancelled,
        _ => QuestionOutcome::Withdrawn,
    }
}

/// A citation at a character boundary of `text` (its end included), with
/// or without its optional fields.
fn citation(rng: &mut XorShift, text: &str) -> Citation {
    let bounds: Vec<usize> = (0..=text.len()).filter(|&at| text.is_char_boundary(at)).collect();
    Citation {
        at: bounds[rng.below(bounds.len())] as u64,
        uri: text_or_short(rng),
        name: short_text(rng),
        title: rng.chance(2).then(|| short_text(rng)),
        description: rng.chance(2).then(|| short_text(rng)),
    }
}

fn text_or_short(rng: &mut XorShift) -> String {
    if rng.chance(2) { "https://docs.rs/serde".into() } else { short_text(rng) }
}

const FAILURE_CATEGORIES: [FailureCategory; 5] = [
    FailureCategory::Service,
    FailureCategory::Limit,
    FailureCategory::Request,
    FailureCategory::Connection,
    FailureCategory::Unknown,
];
const FAILURE_ACTIONS: [FailureAction; 3] =
    [FailureAction::Retry, FailureAction::Login, FailureAction::NewSession];

/// A failure record of one of a few incidents (OpenSpec change
/// `agents-air-extensions`), with or without its optional fields.
pub(crate) fn failure(rng: &mut XorShift, revision: u64) -> Failure {
    Failure {
        incident: ["p1:error", "t1:error"][rng.below(2)].into(),
        revision,
        category: FAILURE_CATEGORIES[rng.below(FAILURE_CATEGORIES.len())],
        severity: if rng.chance(2) { Severity::Warning } else { Severity::Error },
        title: text(rng),
        details: rng.chance(2).then(|| text(rng)),
        reason: rng.chance(2).then(|| short_text(rng)),
        actions: (0..rng.below(4))
            .map(|_| FAILURE_ACTIONS[rng.below(FAILURE_ACTIONS.len())])
            .collect(),
    }
}

fn compaction_status(rng: &mut XorShift) -> CompactionStatus {
    match rng.below(5) {
        0 => CompactionStatus::InProgress,
        1 => CompactionStatus::Completed,
        2 => CompactionStatus::Failed,
        3 => CompactionStatus::Cancelled,
        _ => CompactionStatus::Other { name: short_text(rng) },
    }
}

fn compaction_facts(rng: &mut XorShift) -> CompactionFacts {
    CompactionFacts {
        trigger: rng.chance(2).then(|| match rng.below(4) {
            0 => CompactionTrigger::Manual,
            1 => CompactionTrigger::Automatic,
            2 => CompactionTrigger::Idle,
            _ => CompactionTrigger::Other { name: short_text(rng) },
        }),
        before: rng.chance(2).then(|| rng.next()),
        after: rng.chance(2).then(|| rng.below(1 << 20) as u64),
        took_ms: rng.chance(2).then(|| rng.below(1 << 16) as u64),
    }
}

fn tool_hint(rng: &mut XorShift) -> ToolHint {
    match rng.below(3) {
        // A subagent's call (`agents-air-background-work`) in the command's
        // share.
        0 if rng.chance(3) => ToolHint::Subagent,
        0 => ToolHint::Command {
            description: short_text(rng),
        },
        1 => {
            // A message to a subagent (`agents-messaged-line-from-call`) in
            // the MCP call's share, from what was drawn.
            let (server, tool) = (short_text(rng), short_text(rng));
            if server.len() % 3 == 1 {
                ToolHint::Message { thread: ThreadId((tool.len() % 4) as u32), text: server }
            } else {
                ToolHint::Mcp { server, tool }
            }
        }
        _ => ToolHint::Skill {
            name: short_text(rng),
            path: rng.chance(2).then(|| short_text(rng)),
        },
    }
}

fn entry(rng: &mut XorShift) -> Entry {
    // A failure or a compaction in the notice's share, so the other kinds
    // keep theirs.
    match rng.below(7) {
        5 if rng.chance(3) => {
            let revision = 1 + rng.below(3) as u64;
            Entry::Failure(failure(rng, revision))
        }
        5 if rng.chance(2) => Entry::Compaction {
            compaction: ["c1", "c2"][rng.below(2)].into(),
            status: compaction_status(rng),
            facts: compaction_facts(rng),
            error: rng.chance(3).then(|| short_text(rng)),
            summary: text(rng),
        },
        0 => {
            let text = text(rng);
            let attachments = attachments(rng);
            // From what was drawn, so the generator's stream stays as it was
            // (`agents-air-session-management`).
            let point = point_of(text.len());
            let steered = text.len() % 4 == 1;
            Entry::User { text, attachments, point, steered }
        }
        1 => {
            let text = text(rng);
            let citations = (0..rng.below(3)).map(|_| citation(rng, &text)).collect();
            // From what was drawn, so the generator's stream (and the counts
            // the properties below hold) stays as it was.
            let phase = match text.len() % 5 {
                0 => Some(MessagePhase::Commentary),
                1 => Some(MessagePhase::FinalAnswer),
                _ => None,
            };
            Entry::Agent { text, citations, phase }
        }
        2 => Entry::Thought { text: text(rng) },
        6 => Entry::Relayed { text: text(rng) },
        3 => Entry::Tool {
            // A few calls, so permissions name them.
            call: CALLS[rng.below(CALLS.len())].into(),
            title: text(rng),
            kind: TOOL_KINDS[rng.below(TOOL_KINDS.len())],
            status: TOOL_STATUSES[rng.below(TOOL_STATUSES.len())],
            content: (0..rng.below(4)).map(|_| tool_item(rng)).collect(),
            more: rng.below(3) as u32,
            locations: locations(rng),
            input: rng.chance(2).then(|| text(rng)),
            result: rng.chance(3).then(|| text(rng)),
            hint: rng.chance(3).then(|| tool_hint(rng)),
            backgrounded: rng.chance(4),
        },
        // A question in the notice's share too (`agents-form-elicitation`).
        5 if rng.chance(2) => Entry::Question {
            // Mostly naming a call, so pages reach back for questions too.
            call: (!rng.chance(4)).then(|| CALLS[rng.below(CALLS.len())].to_string()),
            message: text(rng),
            form: form(rng),
            outcome: rng.chance(3).then(|| question_outcome(rng)),
        },
        4 => Entry::Permission {
            call: rng
                .chance(2)
                .then(|| CALLS[rng.below(CALLS.len())].to_string()),
            title: text(rng),
            description: rng.chance(3).then(|| short_text(rng)),
            asks: rng.chance(3).then(|| asked(rng)),
            options: (0..rng.below(4))
                .map(|_| PermissionOption {
                    id: text(rng),
                    name: text(rng),
                    kind: PERMISSION_KINDS[rng.below(PERMISSION_KINDS.len())],
                    cut: false,
                })
                .collect(),
            outcome: rng.chance(3).then(|| outcome(rng)),
        },
        _ => {
            let level = NOTICE_LEVELS[rng.below(NOTICE_LEVELS.len())];
            let weight = if rng.chance(2) { NoticeWeight::Detail } else { NoticeWeight::Normal };
            let text = text(rng);
            // Sent files take a third of the notices, and a subagent's start
            // or a message to one a quarter of the rest, from what was
            // drawn, so the generator's stream stays as it was
            // (`agents-mcp-server`, `agents-subagent-spawn-line`).
            match text.len() {
                len if len % 3 == 1 => sent(&text),
                len if len % 4 == 2 => subagent(&text),
                _ => Entry::Notice { level, weight, text },
            }
        }
    }
}

const CALLS: [&str; 3] = ["call_1", "call_2", "call \"3\""];

fn diff_line(rng: &mut XorShift) -> DiffLine {
    match rng.below(3) {
        0 => DiffLine::Context(text(rng)),
        1 => DiffLine::Added(text(rng)),
        _ => DiffLine::Removed(text(rng)),
    }
}

fn file_op(rng: &mut XorShift) -> FileOp {
    match rng.below(6) {
        0 => FileOp::Add,
        1 => FileOp::Delete,
        2 => FileOp::Modify,
        3 => FileOp::Move { from: text(rng) },
        4 => FileOp::Copy { from: text(rng) },
        _ => FileOp::Other { name: text(rng) },
    }
}

fn exit(rng: &mut XorShift) -> Exit {
    if rng.chance(2) {
        Exit::Code {
            code: rng.next() as i32,
        }
    } else {
        Exit::Signal { name: text(rng) }
    }
}

/// Output text with lines, sometimes past [`ITEM_LIMIT`] so the fold drops
/// its start.
fn output_text(rng: &mut XorShift) -> String {
    if rng.chance(6) {
        let line: String = (0..rng.below(200)).map(|_| CHARS[rng.below(CHARS.len())]).collect();
        let mut text = String::new();
        while text.len() < ITEM_LIMIT + rng.below(ITEM_LIMIT) {
            text.push_str(&line);
            if rng.chance(3) {
                text.push('\n');
            }
        }
        return text;
    }
    text(rng)
}

/// A hunk's start, as the producer makes one (from 1), so the logs built
/// from these items encode and decode; the starts the decoder refuses are
/// `a_hunk_near_the_edges_decodes_numbered_within_u32_or_is_refused`'s.
fn hunk_start(rng: &mut XorShift) -> u32 {
    1 + rng.below(100) as u32
}

pub(crate) fn tool_item(rng: &mut XorShift) -> ToolItem {
    match rng.below(3) {
        0 => ToolItem::Text {
            text: text(rng),
            cut: rng.chance(4),
        },
        1 => ToolItem::Diff(FileChange {
            op: file_op(rng),
            path: text(rng),
            hunks: (0..rng.below(3))
                .map(|_| Hunk {
                    old_start: hunk_start(rng),
                    new_start: hunk_start(rng),
                    lines: (0..rng.below(5)).map(|_| diff_line(rng)).collect(),
                })
                .collect(),
            omitted: rng.below(3) as u32,
        }),
        _ => {
            // An output as the fold leaves one: start empty, append.
            let mut output = Output {
                command: rng.chance(2).then(|| text(rng)),
                cwd: rng.chance(2).then(|| text(rng)),
                ..Output::default()
            };
            output.append(&output_text(rng));
            output.exit = rng.chance(2).then(|| exit(rng));
            ToolItem::Output(output)
        }
    }
}

fn locations(rng: &mut XorShift) -> Vec<Location> {
    (0..rng.below(3))
        .map(|_| Location {
            path: text(rng),
            line: rng.chance(2).then(|| rng.below(1000) as u32),
        })
        .collect()
}

fn slot(rng: &mut XorShift) -> Slot {
    match rng.below(4) {
        0 => Slot::Empty,
        1 => Slot::Waiting {
            text: text(rng),
            attachments: attachments(rng),
        },
        2 => Slot::Sending {
            text: text(rng),
            attachments: attachments(rng),
            how: if rng.chance(2) { SendingHow::Steering } else { SendingHow::Stopping },
        },
        _ => Slot::Held {
            text: text(rng),
            reason: match rng.below(7) {
                0 => HoldReason::Cancelled,
                1 => HoldReason::Failed,
                2 => HoldReason::Stopped { stop: stop(rng) },
                3 => HoldReason::LoginRequired,
                4 => HoldReason::AgentStopped,
                5 => HoldReason::Unconfirmed,
                _ => HoldReason::OutputLost,
            },
            attachments: attachments(rng),
        },
    }
}

/// A prompt's attachments: often none, else up to [`MAX_ATTACHMENTS`] of
/// either kind (OpenSpec change `agents-prompt-context`).
fn attachments(rng: &mut XorShift) -> Vec<Attachment> {
    if rng.chance(2) {
        return Vec::new();
    }
    (0..rng.below(MAX_ATTACHMENTS + 1))
        .map(|_| {
            // A place in the text or anywhere: the fold carries it unread
            // (OpenSpec change `agents-prompt-paste-attachment`).
            let at = match rng.below(4) {
                0 => Some(rng.below(16) as u64),
                1 => Some(rng.next()),
                _ => None,
            };
            match rng.below(3) {
                0 => Attachment::Link {
                    path: text(rng),
                    name: text(rng),
                    at,
                },
                1 => Attachment::Text {
                    id: AttachmentId(rng.next()),
                    name: text(rng),
                    bytes: rng.next(),
                    at,
                },
                _ => Attachment::Image {
                    id: AttachmentId(rng.next()),
                    name: text(rng),
                    kind: ImageType::ALL[rng.below(ImageType::ALL.len())],
                    bytes: rng.next(),
                    at,
                },
            }
        })
        .collect()
}

fn turn(rng: &mut XorShift) -> TurnState {
    match rng.below(6) {
        0 => TurnState::Idle,
        1 => TurnState::Working,
        2 => TurnState::Blocked,
        3 => TurnState::Cancelling,
        4 => TurnState::Ended { stop: stop(rng) },
        _ => TurnState::Failed { message: text(rng), limit: limit_hit(rng) },
    }
}

/// A refused turn's limit, or none (`agents-quota-status` decision 5),
/// drawn from a generator of its own seeded from `rng`'s state without
/// advancing it, so the seeded streams other tests were tuned on stay.
fn limit_hit(rng: &XorShift) -> Option<LimitHit> {
    let mut own = XorShift::new(rng.0 ^ 0x1141_7000_0000_0001);
    own.chance(2).then(|| LimitHit {
        pool: own.chance(2).then(|| text(&mut own)),
        meter: own.chance(2).then(|| text(&mut own)),
        resets_at: own.chance(2).then(|| own.next() >> 20),
    })
}

/// An agent's quota, or none (`agents-quota-status` decision 3), from its
/// own generator as [`limit_hit`]'s.
pub(crate) fn quota(rng: &XorShift) -> Option<QuotaSnapshot> {
    let mut own = XorShift::new(rng.0 ^ 0x9407_a000_0000_0001);
    if !own.chance(2) {
        return None;
    }
    let own = &mut own;
    let windows = |own: &mut XorShift| match own.below(5) {
        0 => WindowLength::Unstated,
        1 => WindowLength::Minutes(own.below(100_000) as u64 + 1),
        2 => WindowLength::Months(own.below(24) as u32 + 1),
        3 => WindowLength::parse(&text(own)),
        _ => WindowLength::Minutes(300),
    };
    let extra = |own: &mut XorShift| {
        let mut map = serde_json::Map::new();
        if own.chance(3) {
            map.insert(text(own), json!({"x": own.below(9)}));
        }
        map
    };
    let pools = (0..own.below(4))
        .map(|_| QuotaPool {
            id: text(own),
            label: own.chance(2).then(|| text(own)),
            description: own.chance(3).then(|| text(own)),
            url: own.chance(3).then(|| text(own)),
            state: PoolState::from(text(own)),
            meters: (0..own.below(3))
                .map(|_| QuotaMeter {
                    id: text(own),
                    label: own.chance(2).then(|| text(own)),
                    window: windows(own),
                    share: own.chance(2).then(|| Share::from_tenths(own.below(2000) as u32)),
                    amounts: own.chance(3).then(|| Amounts {
                        used_nano: own.chance(2).then(|| Nano::new(own.next() >> 8)),
                        limit_nano: own.chance(2).then(|| Nano::new(own.next() >> 8)),
                        remaining_nano: own.chance(2).then(|| Nano::new(own.next() >> 8)),
                        unit: Unit::from(text(own)),
                    }),
                    resets_at: own.chance(2).then(|| own.next() >> 30),
                    status: MeterStatus::from(text(own)),
                    extra: extra(own),
                })
                .collect(),
            extra: extra(own),
        })
        .collect();
    Some(QuotaSnapshot {
        source: QuotaSource::from(text(own)),
        observed_at: own.next() >> 30,
        pools,
        extra: extra(own),
        omitted: if own.chance(4) { own.below(8) as u32 } else { 0 },
    })
}

fn agent_turn(rng: &mut XorShift) -> AgentTurn {
    match rng.below(3) {
        0 => AgentTurn::Idle,
        1 => AgentTurn::Running,
        _ => AgentTurn::Stopping,
    }
}

fn login_method(rng: &mut XorShift) -> LoginMethod {
    LoginMethod {
        id: text(rng),
        name: text(rng),
        description: rng.chance(2).then(|| text(rng)),
        kind: if rng.chance(2) {
            LoginKind::Agent
        } else {
            LoginKind::Terminal {
                args: (0..rng.below(3)).map(|_| text(rng)).collect(),
                env: (0..rng.below(3)).map(|_| (text(rng), text(rng))).collect(),
            }
        },
    }
}

fn agent(rng: &mut XorShift) -> AgentState {
    match rng.below(9) {
        0 => AgentState::starting(),
        7 => AgentState::starting_in(match rng.below(4) {
            0 => StartStage::Launching,
            1 => StartStage::Opening,
            2 => StartStage::Continuing,
            _ => StartStage::Applying,
        }),
        6 => AgentState::Choosing {
            message: rng.chance(2).then(|| text(rng)),
        },
        1 => AgentState::Ready {
            name: rng.chance(2).then(|| text(rng)),
            version: rng.chance(2).then(|| text(rng)),
            steering: rng.chance(2),
        },
        2 => AgentState::LoginRequired {
            message: text(rng),
            methods: (0..rng.below(4)).map(|_| login_method(rng)).collect(),
        },
        3 => AgentState::Failed { message: text(rng) },
        4 => AgentState::Lost { message: text(rng) },
        5 => AgentState::LoggingIn {
            method: text(rng),
            name: text(rng),
        },
        _ => AgentState::Exited {
            code: rng.chance(2).then(|| rng.next() as i32),
            stderr: text(rng),
        },
    }
}

const CONTINUATIONS: [Continuation; 4] = [
    Continuation::ResumeAndLoad,
    Continuation::Resume,
    Continuation::Load,
    Continuation::Neither,
];

fn conversation(rng: &mut XorShift) -> Conversation {
    let id = text(rng);
    // From what was drawn, so the generator's stream stays as it was.
    let fork = id.len().is_multiple_of(2);
    Conversation {
        id,
        cwd: text(rng),
        continuation: CONTINUATIONS[rng.below(CONTINUATIONS.len())],
        title: rng.chance(2).then(|| text(rng)),
        usage: rng.chance(2).then(|| ContextUsage {
            used: rng.below(1 << 20) as u64,
            size: if rng.chance(8) { 0 } else { rng.below(1 << 21) as u64 },
        }),
        retitle: rng.chance(2),
        fork,
        details: Box::new(details(rng)),
    }
}

/// A user entry's point, or none, chosen by `seed` (a length already
/// drawn) rather than by a draw.
fn point_of(seed: usize) -> Option<Point> {
    let uses = match seed % 4 {
        0 => return None,
        1 => PointUse::Fork,
        2 => PointUse::Rewind,
        _ => PointUse::ForkAndRewind,
    };
    Some(Point {
        cursor: format!("before:{seed}"),
        uses,
    })
}

/// A conversation's details, each part present or not, its raw maps with
/// a key of any JSON type (`agents-session-info` decision 14).
fn details(rng: &mut XorShift) -> SessionDetails {
    let raw = |rng: &mut XorShift| {
        let mut map = serde_json::Map::new();
        if rng.chance(2) {
            let value = match rng.below(4) {
                0 => serde_json::Value::Null,
                1 => serde_json::Value::from(text(rng)),
                2 => serde_json::json!({"threadStatus": {"type": text(rng), "activeFlags": [text(rng)]}}),
                _ => serde_json::json!(rng.below(1 << 20) as f64 / 7.0),
            };
            map.insert(text(rng), value);
        }
        map
    };
    // `files` (`agents-usage-codex`) draws from a generator of its own,
    // seeded from this one's state without advancing it, so the seeded
    // streams the other tests' thresholds were tuned on stay as they were.
    let files = raw(&mut XorShift::new(rng.0 ^ 0xf11e_5000_0000_0001));
    SessionDetails {
        updated_at: rng.chance(2).then(|| text(rng)),
        cost: rng.chance(2).then(|| Cost {
            amount: serde_json::Number::from_f64(rng.below(1 << 20) as f64 / 1000.0).unwrap_or_else(|| 0.into()),
            currency: text(rng),
        }),
        info: raw(rng),
        usage: raw(rng),
        files,
        omitted: if rng.chance(4) { rng.below(8) as u64 } else { 0 },
        quota: quota(rng),
        login: login(rng),
        spent: spent(rng),
    }
}

/// An agent's login, or none (`agents-billing-plan` decision 1), from its
/// own generator as [`limit_hit`]'s.
fn login(rng: &XorShift) -> Option<Login> {
    let mut own = XorShift::new(rng.0 ^ 0x1091_4000_0000_0001);
    own.chance(2).then(|| Login {
        kind: match own.below(7) {
            0 => AccountKind::Subscription,
            1 => AccountKind::ApiKey,
            2 => AccountKind::External,
            3 => AccountKind::Gateway,
            4 => AccountKind::None,
            5 => AccountKind::Unstated,
            _ => AccountKind::from(text(&mut own)),
        },
        plan: own.chance(2).then(|| text(&mut own)),
        label: own.chance(2).then(|| text(&mut own)),
    })
}

/// A conversation's total cost, maybe empty (decision 6), as [`login`]'s.
fn spent(rng: &XorShift) -> Vec<SpentCost> {
    let mut own = XorShift::new(rng.0 ^ 0x59e2_7000_0000_0001);
    (0..own.below(4))
        .map(|_| SpentCost {
            billing: match own.below(3) {
                0 => Billing::Billed,
                1 => Billing::Subscription,
                _ => Billing::Unknown,
            },
            currency: text(&mut own),
            nano: Nano::new(own.next() >> 8),
        })
        .collect()
}

fn short_text(rng: &mut XorShift) -> String {
    (0..rng.below(6))
        .map(|_| CHARS[rng.below(CHARS.len())])
        .collect()
}

fn commands(rng: &mut XorShift) -> Vec<SlashCommand> {
    (0..rng.below(4))
        .map(|_| {
            let name = short_text(rng);
            let description = short_text(rng);
            let hint = rng.chance(2).then(|| short_text(rng));
            // From what was drawn, drawing nothing more.
            let sets = name.len().is_multiple_of(3).then(|| SetsOption {
                option: description.clone(),
                value: name.clone(),
                reset: hint.clone(),
            });
            let prefix = description.len().is_multiple_of(2);
            SlashCommand {
                name,
                description,
                hint,
                skill: rng.chance(3).then(|| SkillMark { path: short_text(rng) }),
                sets,
                prefix,
            }
        })
        .collect()
}

const MODE_KINDS: [ModeKind; 4] = [ModeKind::Standard, ModeKind::Plan, ModeKind::AutoReview, ModeKind::FullAccess];

pub(crate) fn session_option(rng: &mut XorShift) -> SessionOption {
    let category = match rng.below(5) {
        0 => OptionCategory::Mode,
        1 => OptionCategory::Model,
        2 => OptionCategory::ModelConfig,
        3 => OptionCategory::ThoughtLevel,
        _ => OptionCategory::Other {
            name: short_text(rng),
        },
    };
    let kind = if rng.chance(3) {
        OptionControl::Toggle { on: rng.chance(2) }
    } else {
        OptionControl::Select {
            current: short_text(rng),
            choices: (0..rng.below(4))
                .map(|_| OptionChoice {
                    value: short_text(rng),
                    name: short_text(rng),
                    description: rng.chance(2).then(|| short_text(rng)),
                    group: rng.chance(2).then(|| short_text(rng)),
                    efforts: rng.chance(3).then(|| ChoiceEfforts {
                        values: (0..rng.below(4)).map(|_| short_text(rng)).collect(),
                        recommended: short_text(rng),
                    }),
                    mode: rng.chance(3).then(|| MODE_KINDS[rng.below(MODE_KINDS.len())]),
                })
                .collect(),
        }
    };
    SessionOption {
        id: short_text(rng),
        name: short_text(rng),
        description: rng.chance(2).then(|| short_text(rng)),
        category,
        kind,
        default: rng.chance(3).then(|| OptionDefault {
            choice: short_text(rng),
            resolves_to: short_text(rng),
        }),
        recommended: rng.chance(3).then(|| short_text(rng)),
    }
}

fn options(rng: &mut XorShift) -> Vec<SessionOption> {
    (0..rng.below(4)).map(|_| session_option(rng)).collect()
}

/// A list's page: whole half the time, else any place and count, some
/// past their bounds.
fn list_page(rng: &mut XorShift) -> ListPage {
    if rng.chance(2) {
        return ListPage::WHOLE;
    }
    ListPage {
        index: rng.below(4) as u16,
        count: rng.below(MAX_LIST_PAGES + 2) as u16,
    }
}

/// One of a few plan ids, the unnamed one among them, so plans replace
/// each other.
fn plan_id(rng: &mut XorShift) -> String {
    ["", "a", "b"][rng.below(3)].into()
}

pub(crate) fn plan(rng: &mut XorShift) -> Plan {
    let body = if rng.chance(3) {
        PlanBody::Markdown {
            text: text(rng),
            path: rng.chance(2).then(|| short_text(rng)),
            cut: rng.chance(4),
        }
    } else {
        PlanBody::Items {
            items: (0..rng.below(4))
                .map(|_| PlanItem {
                    text: short_text(rng),
                    status: match rng.below(5) {
                        0 => ItemStatus::Pending,
                        1 => ItemStatus::InProgress,
                        2 => ItemStatus::Completed,
                        3 => ItemStatus::Cancelled,
                        _ => ItemStatus::Other {
                            name: short_text(rng),
                        },
                    },
                    priority: match rng.below(4) {
                        0 => Priority::High,
                        1 => Priority::Medium,
                        2 => Priority::Low,
                        _ => Priority::Other {
                            name: short_text(rng),
                        },
                    },
                })
                .collect(),
            omitted: if rng.chance(4) { rng.below(3) as u32 } else { 0 },
        }
    };
    Plan {
        id: plan_id(rng),
        body,
    }
}

fn tool_changed(rng: &mut XorShift, id: EntryId) -> Event {
    Event::ToolChanged {
        id,
        title: rng.chance(2).then(|| text(rng)),
        kind: rng
            .chance(2)
            .then(|| TOOL_KINDS[rng.below(TOOL_KINDS.len())]),
        status: rng
            .chance(2)
            .then(|| TOOL_STATUSES[rng.below(TOOL_STATUSES.len())]),
        locations: rng.chance(3).then(|| locations(rng)),
        input: rng.chance(3).then(|| rng.chance(2).then(|| text(rng))),
        result: rng.chance(3).then(|| rng.chance(2).then(|| text(rng))),
        more: rng.chance(4).then(|| rng.below(3) as u32),
        hint: rng.chance(4).then(|| tool_hint(rng)),
        backgrounded: rng.chance(5),
    }
}

/// A `Compacted` of entry `id`.
fn compacted(rng: &mut XorShift, id: EntryId) -> Event {
    Event::Compacted {
        id,
        status: compaction_status(rng),
        facts: compaction_facts(rng),
        error: rng.chance(3).then(|| short_text(rng)),
        clear_summary: rng.chance(3),
    }
}

/// A `Suggested`, setting or clearing the prediction.
fn suggested(rng: &mut XorShift) -> Event {
    Event::Suggested {
        text: rng.chance(4).then(|| text(rng)).or_else(|| rng.chance(3).then(|| "Run the tests".into())),
    }
}

const TASK_IDS: [&str; 3] = ["t1", "t2", "autonomous-turn-1"];

/// A subagent's record, of one of four threads.
fn child(rng: &mut XorShift) -> Child {
    let state = match rng.below(3) {
        0 => ChildState::Running,
        1 => ChildState::Blocked,
        _ => ChildState::Ended {
            end: match rng.below(5) {
                0 => ChildEnd::Completed,
                1 => ChildEnd::Failed,
                2 => ChildEnd::Cancelled,
                3 => ChildEnd::Disconnected,
                _ => ChildEnd::Other { name: short_text(rng) },
            },
        },
    };
    Child {
        thread: ThreadId(1 + rng.below(4) as u32),
        parent: rng.chance(3).then(|| ThreadId(1 + rng.below(4) as u32)),
        name: short_text(rng),
        task: text(rng),
        call: rng.chance(2).then(|| EntryId(1 + rng.below(8) as u64)),
        state,
    }
}

/// What a permission request asked.
fn asked(rng: &mut XorShift) -> Asked {
    Asked {
        run: match rng.below(5) {
            0 => None,
            1 => Some(AskedRun::Unread),
            2 => Some(AskedRun::Missing),
            3 => Some(AskedRun::Garbled),
            _ => Some(AskedRun::Command(AskedCommand {
                text: text(rng),
                cwd: rng.chance(2).then(|| AskedDir {
                    path: short_text(rng),
                    session: rng.chance(2),
                }),
                cut: rng.chance(4),
            })),
        },
        input: rng.chance(2).then(|| text(rng)),
        // From a copy, as in [`background_event`].
        by_hand: match XorShift(rng.0).below(5) {
            0 => Some(ByHand::Unread),
            1 => Some(ByHand::UnknownField { name: "cmd".into() }),
            2 => Some(ByHand::Unknown),
            _ => None,
        },
    }
}

/// A subagent's request, of one of four threads and four entries, waiting
/// on a person or, once in eight, not one the fold takes.
fn ask(rng: &mut XorShift) -> Ask {
    let answered = rng.chance(8);
    Ask {
        thread: ThreadId(1 + rng.below(4) as u32),
        entry: EntryId(1 + rng.below(4) as u64),
        request: Entry::Permission {
            call: rng.chance(2).then(|| CALLS[rng.below(CALLS.len())].into()),
            title: text(rng),
            description: rng.chance(3).then(|| text(rng)),
            asks: rng.chance(3).then(|| asked(rng)),
            options: vec![PermissionOption {
                id: "allow".into(),
                name: "Allow".into(),
                kind: PERMISSION_KINDS[rng.below(PERMISSION_KINDS.len())],
                cut: false,
            }],
            outcome: answered.then_some(PermissionOutcome::Cancelled),
        },
        call: rng.chance(2).then(|| Entry::tool(short_text(rng), text(rng), ToolKind::Execute, ToolStatus::Pending)),
    }
}

/// A background task, of one of three ids.
fn background_task(rng: &mut XorShift) -> BackgroundTask {
    let kind = match rng.below(6) {
        0 => TaskKind::Shell,
        1 => TaskKind::Workflow,
        2 => TaskKind::Monitor,
        3 => TaskKind::Task,
        4 => TaskKind::Turn,
        _ => TaskKind::Other { name: short_text(rng) },
    };
    let states = [
        TaskState::Running,
        TaskState::Paused,
        TaskState::Completed,
        TaskState::Failed,
        TaskState::Stopped,
        TaskState::Lost,
    ];
    BackgroundTask {
        id: TASK_IDS[rng.below(TASK_IDS.len())].into(),
        thread: rng.chance(3).then(|| ThreadId(1 + rng.below(4) as u32)),
        name: short_text(rng),
        kind,
        description: rng.chance(2).then(|| text(rng)),
        summary: rng.chance(3).then(|| short_text(rng)),
        output: rng.chance(3).then(|| short_text(rng)),
        call: rng.chance(2).then(|| EntryId(1 + rng.below(8) as u64)),
        state: states[rng.below(states.len())],
        stoppable: rng.chance(2),
    }
}

/// The agent's goal, or none.
fn goal(rng: &mut XorShift) -> Option<Goal> {
    let statuses = [
        GoalStatus::Active,
        GoalStatus::Paused,
        GoalStatus::Blocked,
        GoalStatus::Limited,
        GoalStatus::Complete,
    ];
    (!rng.chance(4)).then(|| Goal {
        objective: text(rng),
        status: statuses[rng.below(statuses.len())],
        tokens: rng.chance(2).then(|| rng.next() >> rng.below(64)),
        budget: rng.chance(3).then(|| rng.next() >> rng.below(64)),
        seconds: rng.chance(2).then(|| rng.below(100_000) as u64),
        actions: GoalAction::ALL.into_iter().filter(|_| rng.chance(2)).collect(),
    })
}

/// Remote Control's state, or not known.
fn remote_control(rng: &mut XorShift) -> Option<RemoteControl> {
    match rng.below(5) {
        0 => None,
        1 => Some(RemoteControl::Off),
        2 => Some(RemoteControl::Changing { on: rng.chance(2) }),
        3 => Some(RemoteControl::On { link: None }),
        _ => Some(RemoteControl::On { link: RemoteLink::parse(&format!("https://claude.ai/code/{}", rng.next())) }),
    }
}

/// A `Child`, `Asked`, `AskSettled`, `Task`, `TaskRemoved`, `Goal`,
/// `RemoteControl`, or `Rules`: each applies to any log.
fn background_event(rng: &mut XorShift) -> Event {
    match rng.below(6) {
        4 => {
            let mut ask = ask(rng);
            if let Entry::Permission { outcome, .. } = &mut ask.request {
                *outcome = None;
            }
            Event::Asked(Box::new(ask))
        }
        5 => Event::AskSettled {
            thread: ThreadId(1 + rng.below(4) as u32),
            entry: EntryId(1 + rng.below(4) as u64),
        },
        0 => Event::Child { child: child(rng) },
        1 => Event::Task { task: background_task(rng) },
        2 => Event::TaskRemoved {
            id: TASK_IDS[rng.below(TASK_IDS.len())].into(),
        },
        _ => {
            let goal = goal(rng);
            // Chosen from a copy of the generator, so the logs' other events,
            // which the properties count forms of, are drawn as before.
            let mut aside = XorShift(rng.0);
            match aside.below(4) {
                0 => Event::Rules { state: rules(&mut aside) },
                1 | 2 => Event::RemoteControl { state: remote_control(&mut aside) },
                _ => Event::Goal { goal },
            }
        }
    }
}

/// Any event, with ids near the log's, valid or not.
fn event(rng: &mut XorShift, near: u64) -> Event {
    let id = EntryId(near.saturating_sub(3) + rng.below(6) as u64);
    match rng.below(29) {
        27 => Event::Asked(Box::new(ask(rng))),
        28 if near % 3 == 1 => Event::SentLooked {
            id,
            files: match sent(&text(rng)) {
                Entry::Sent { files: SentFiles::Looked { files }, .. } => files,
                _ => Vec::new(),
            },
        },
        28 => Event::Cut { id, entry: entry(rng) },
        25 => Event::Pointed {
            id,
            point: point_of(rng.below(8)),
        },
        26 => Event::Rewound { from: id },
        23 => Event::AgentTurn { state: agent_turn(rng) },
        22 => Event::Replied {
            id,
            outcome: question_outcome(rng),
        },
        20 => Event::Cleared { through: id, listed: rng.chance(2) },
        21 => Event::PlanAppended {
            id: plan_id(rng),
            text: text(rng),
            cut: rng.chance(4),
        },
        17 => {
            let revision = rng.below(5) as u64;
            Event::Revised {
                id,
                failure: failure(rng, revision),
            }
        }
        18 => compacted(rng, id),
        // The background work (`agents-air-background-work`) in half the
        // predictions' share.
        19 if rng.chance(2) => background_event(rng),
        19 => suggested(rng),
        0 => Event::Added {
            id,
            entry: entry(rng),
        },
        1 => Event::Appended {
            id,
            text: text(rng),
        },
        2 => tool_changed(rng, id),
        10 => Event::ToolItems {
            id,
            from: rng.below(5) as u32,
            items: (0..rng.below(3)).map(|_| tool_item(rng)).collect(),
        },
        11 => Event::ToolOutput {
            id,
            item: rng.below(4) as u32,
            text: output_text(rng),
            exit: rng.chance(3).then(|| exit(rng)),
        },
        3 => Event::Answered {
            id,
            outcome: outcome(rng),
        },
        4 => Event::Queue { slot: slot(rng) },
        5 => Event::Turn { state: turn(rng) },
        6 => Event::Agent { state: agent(rng) },
        7 => Event::Conversation {
            conversation: conversation(rng),
        },
        8 => Event::Trimmed {
            through: id,
            dropped: rng.below(4) as u64,
        },
        // Whole lists, and pages of any place and count, out of order or
        // not, `more` naming a select or not (`agents-bounds-no-silent-loss`).
        12 => Event::Commands {
            commands: commands(rng),
            page: list_page(rng),
        },
        13 => Event::Options {
            more: rng.chance(3).then(|| MoreChoices {
                option: short_text(rng),
                choices: Vec::new(),
            }),
            options: options(rng),
            page: list_page(rng),
        },
        14 => Event::Plan { plan: plan(rng) },
        15 => Event::PlanRemoved { id: plan_id(rng) },
        16 => Event::Cited {
            id,
            citation: Citation {
                at: rng.below(40) as u64,
                ..citation(rng, "")
            },
        },
        _ => Event::Window {
            from: id,
            earlier: rng.below(4) as u64,
        },
    }
}

/// `plan` whole, or, when it is a Markdown plan with a path and the log
/// holds a Markdown plan of its id, its text appended to that plan
/// (`agents-air-codex`). Draws nothing more from the generator, so the
/// logs other properties count stay as they were.
fn appended_or_whole(plan: Plan, transcript: &Transcript) -> Event {
    let held = transcript
        .plans()
        .iter()
        .any(|held| held.id == plan.id && matches!(held.body, PlanBody::Markdown { .. }));
    match plan.body {
        PlanBody::Markdown {
            text,
            path: Some(_),
            cut,
        } if held => Event::PlanAppended { id: plan.id, text, cut },
        PlanBody::Markdown { .. } | PlanBody::Items { .. } => Event::Plan { plan },
    }
}

/// Any event, valid or not, near the first ids.
pub(crate) fn any_event(rng: &mut XorShift) -> Event {
    event(rng, 3)
}

/// A valid log, built only from events that apply: entries of every kind,
/// appends, tool changes, answers, trims, and every kind of slot.
pub(crate) fn random_transcript(rng: &mut XorShift) -> Transcript {
    let mut transcript = Transcript::new();
    for _ in 0..rng.below(40) {
        step(rng, &mut transcript);
    }
    transcript
}

/// One random valid change to a log, applied, and the event that made it
/// (a trim's `Trimmed` included); `None` when the change drawn had nothing
/// to act on.
fn step(rng: &mut XorShift, transcript: &mut Transcript) -> Option<Event> {
    let ids: Vec<(EntryId, Entry)> = transcript
        .entries()
        .map(|(id, entry)| (id, entry.clone()))
        .collect();
    let event = match rng.below(9) {
        0..=2 => Event::Added {
            id: transcript.next_id(),
            entry: entry(rng),
        },
        3 => {
            let (id, _) = ids.iter().rev().find(|(_, entry)| {
                matches!(
                    entry,
                    Entry::User { .. }
                        | Entry::Agent { .. }
                        | Entry::Thought { .. }
                        | Entry::Relayed { .. }
                        | Entry::Compaction { .. }
                )
            })?;
            match (rng.below(3), ids.iter().rev().find(|(_, entry)| matches!(entry, Entry::Agent { .. }))) {
                (0, Some((agent, Entry::Agent { text, citations, .. }))) if citations.len() < MAX_CITATIONS => {
                    Event::Cited {
                        id: *agent,
                        citation: citation(rng, text),
                    }
                }
                _ => Event::Appended {
                    id: *id,
                    text: text(rng),
                },
            }
        }
        4 => {
            let tools: Vec<&(EntryId, Entry)> = ids
                .iter()
                .filter(|(_, entry)| matches!(entry, Entry::Tool { .. }))
                .collect();
            let (id, entry) = tools.get(rng.below(tools.len()))?;
            let Entry::Tool { content, .. } = entry else {
                return None;
            };
            let outputs: Vec<usize> = content
                .iter()
                .enumerate()
                .filter(|(_, item)| matches!(item, ToolItem::Output(_)))
                .map(|(index, _)| index)
                .collect();
            match rng.below(3) {
                0 => tool_changed(rng, *id),
                1 => Event::ToolItems {
                    id: *id,
                    from: rng.below(content.len() + 1) as u32,
                    items: (0..rng.below(3)).map(|_| tool_item(rng)).collect(),
                },
                _ => Event::ToolOutput {
                    id: *id,
                    item: *outputs.get(rng.below(outputs.len()))? as u32,
                    text: output_text(rng),
                    exit: rng.chance(3).then(|| exit(rng)),
                },
            }
        }
        5 => {
            let (id, entry) = ids.iter().find(|(_, entry)| {
                matches!(entry, Entry::Permission { outcome: None, .. } | Entry::Question { outcome: None, .. })
            })?;
            if matches!(entry, Entry::Question { .. }) {
                Event::Replied {
                    id: *id,
                    outcome: question_outcome(rng),
                }
            } else {
                Event::Answered {
                    id: *id,
                    outcome: outcome(rng),
                }
            }
        }
        6 => match rng.below(4) {
            0 => {
                // A later revision of a failure (`agents-air-extensions`).
                let (id, held, incident) = ids.iter().rev().find_map(|(id, entry)| {
                    if let Entry::Failure(failure) = entry {
                        Some((*id, failure.revision, failure.incident.clone()))
                    } else {
                        None
                    }
                })?;
                let revision = held + 1 + rng.below(2) as u64;
                Event::Revised {
                    id,
                    failure: Failure { incident, ..failure(rng, revision) },
                }
            }
            1 => {
                let (id, _) = ids
                    .iter()
                    .rev()
                    .find(|(_, entry)| matches!(entry, Entry::Compaction { .. }))?;
                compacted(rng, *id)
            }
            // A look at sent files that ends takes the prediction's place.
            2 => match (suggested(rng), looked(&ids)) {
                (_, Some(looked)) => looked,
                (suggested, None) => suggested,
            },
            _ => Event::Queue { slot: slot(rng) },
        },
        7 => match rng.below(7) {
            // The agent's own turn (`agents-form-elicitation`) takes a third
            // of the turn's draws, chosen by the log's length so the
            // generator's sequence, and the logs other properties count,
            // stay as they were.
            0 if transcript.next_id().0 % 3 == 1 => {
                let _drawn = turn(rng);
                Event::AgentTurn {
                    state: [AgentTurn::Idle, AgentTurn::Running, AgentTurn::Stopping]
                        [transcript.entries().count() % 3],
                }
            }
            0 => Event::Turn { state: turn(rng) },
            1 => Event::Agent { state: agent(rng) },
            2 => Event::commands(commands(rng)),
            3 => Event::options(options(rng)),
            4 => appended_or_whole(plan(rng), transcript),
            5 => Event::PlanRemoved { id: plan_id(rng) },
            // The background work (`agents-air-background-work`) takes half
            // the conversation's draws.
            6 if rng.chance(2) => background_event(rng),
            _ => Event::Conversation {
                conversation: conversation(rng),
            },
        },
        // An entry cut in place, to any size (`agents-breadcrumb-menus`).
        _ if rng.chance(4) => {
            let (id, entry) = ids.get(rng.below(ids.len()))?;
            Event::Cut {
                id: *id,
                entry: entry.cut_within(rng.below(400)),
            }
        }
        _ => {
            let limit = transcript.encoded_len() / (1 + rng.below(4));
            return transcript.trim_to(limit);
        }
    };
    assert_eq!(transcript.apply(&event), Ok(()), "{event:?}");
    Some(event)
}

/// Field names and tag values of the encoding, so random objects reach the
/// decoder's branches.
const WORDS: &[&str] = &[
    "event",
    "added",
    "appended",
    "tool_changed",
    "answered",
    "queue",
    "turn",
    "agent",
    "trimmed",
    "cleared",
    "pointed",
    "rewound",
    "child",
    "task",
    "task_removed",
    "goal",
    "remote_control",
    "remote",
    "changing",
    "link",
    "https://claude.ai/code/session_1",
    "rules",
    "ruled",
    "rule",
    "list",
    "broken",
    "paused",
    "by_hand",
    "why",
    "unknown_field",
    "subagent",
    "backgrounded",
    "steered",
    "sent",
    "sent_looked",
    "files",
    "looking",
    "looked",
    "there",
    "not_shown",
    "original",
    "why",
    "missing",
    "caption",
    "path",
    "bytes",
    "modified",
    "thread",
    "end",
    "log",
    "objective",
    "point",
    "cursor",
    "uses",
    "fork_and_rewind",
    "id",
    "entry",
    "text",
    "title",
    "kind",
    "status",
    "outcome",
    "slot",
    "state",
    "through",
    "dropped",
    "type",
    "user",
    "thought",
    "tool",
    "permission",
    "notice",
    "call",
    "options",
    "name",
    "level",
    "waiting",
    "held",
    "reason",
    "hold",
    "stop",
    "ended",
    "failed",
    "message",
    "ready",
    "exited",
    "code",
    "stderr",
    "selected",
    "cancelled",
    "conversation",
    "continuation",
    "cwd",
    "resume_and_load",
    "resume",
    "load",
    "neither",
    "lost",
    "option",
    "end_turn",
    "other",
    "read",
    "pending",
    "info",
    "allow_once",
    "login_required",
    "logging_in",
    "methods",
    "method",
    "kind",
    "terminal",
    "args",
    "env",
    "description",
    "window",
    "from",
    "earlier",
    "tool_items",
    "tool_output",
    "item",
    "items",
    "diff",
    "output",
    "hunks",
    "old_start",
    "new_start",
    "lines",
    " a",
    "+b",
    "-c",
    "op",
    "modify",
    "move",
    "path",
    "omitted",
    "partial",
    "exit",
    "signal",
    "locations",
    "line",
    "input",
    "result",
    "more",
    "cut",
    "content",
    "commands",
    "hint",
    "category",
    "control",
    "select",
    "toggle",
    "current",
    "choices",
    "value",
    "group",
    "on",
    "mode",
    "model",
    "model_config",
    "thought_level",
    "plan",
    "plan_appended",
    "plan_removed",
    "phase",
    "commentary",
    "final_answer",
    "sets",
    "reset",
    "body",
    "markdown",
    "priority",
    "in_progress",
    "completed",
    "high",
    "medium",
    "low",
    "failure",
    "compaction",
    "revised",
    "compacted",
    "suggested",
    "incident",
    "revision",
    "severity",
    "warning",
    "error",
    "limit",
    "unknown",
    "details",
    "actions",
    "retry",
    "new_session",
    "facts",
    "trigger",
    "automatic",
    "before",
    "after",
    "took_ms",
    "summary",
    "clear_summary",
    "recommended",
    "efforts",
    "values",
    "full_access",
    "skill",
    "mcp",
    "command",
    "server",
    "question",
    "replied",
    "agent_turn",
    "running",
    "stopping",
    "form",
    "fields",
    "key",
    "required",
    "single",
    "multi",
    "number",
    "integer",
    "boolean",
    "format",
    "email",
    "uri",
    "date",
    "date_time",
    "min_length",
    "max_length",
    "pattern",
    "minimum",
    "maximum",
    "min_items",
    "max_items",
    "default",
    "preview",
    "answered",
    "skipped",
    "withdrawn",
    "many",
];

fn random_json(rng: &mut XorShift, depth: usize) -> Value {
    match rng.below(if depth == 0 { 5 } else { 7 }) {
        0 => Value::Null,
        1 => Value::Bool(rng.chance(2)),
        2 => match rng.below(4) {
            0 => json!(-1 - rng.below(1000) as i64),
            1 => json!(u64::MAX - rng.below(2) as u64),
            2 => json!(1.5),
            _ => json!(rng.below(10)),
        },
        3 | 4 => Value::String(if rng.chance(3) {
            text(rng)
        } else {
            WORDS[rng.below(WORDS.len())].to_string()
        }),
        5 => Value::Array(
            (0..rng.below(4))
                .map(|_| random_json(rng, depth - 1))
                .collect(),
        ),
        _ => Value::Object(
            (0..rng.below(6))
                .map(|_| {
                    (
                        WORDS[rng.below(WORDS.len())].to_string(),
                        random_json(rng, depth - 1),
                    )
                })
                .collect(),
        ),
    }
}

/// A valid event's value with one field somewhere replaced, dropped or
/// added.
fn mutated(rng: &mut XorShift, value: &mut Value) {
    match value {
        Value::Object(object) if !object.is_empty() && rng.chance(2) => {
            let keys: Vec<String> = object.keys().cloned().collect();
            let key = &keys[rng.below(keys.len())];
            if let Some(inner) = object.get_mut(key)
                && rng.chance(2)
            {
                mutated(rng, inner);
                return;
            }
            match rng.below(3) {
                0 => {
                    object.remove(key);
                }
                1 => {
                    object.insert(key.clone(), random_json(rng, 2));
                }
                _ => {
                    object.insert(
                        WORDS[rng.below(WORDS.len())].to_string(),
                        random_json(rng, 2),
                    );
                }
            }
        }
        _ => *value = random_json(rng, 2),
    }
}

/// `QuotaSnapshot::from_value` (`agents-quota-status`), as the client reads
/// a ledger's limits: never a panic, and what decodes round-trips.
#[test]
fn the_quota_decoder_never_panics_on_random_or_mutated_values() {
    let mut rng = XorShift::new(0x9407_0001);
    let (mut decoded, mut refused) = (0usize, 0usize);
    for _ in 0..3000 {
        let value = match quota(&rng) {
            Some(snapshot) if !rng.chance(4) => {
                let mut value = snapshot.to_value();
                mutated(&mut rng, &mut value);
                value
            }
            Some(_) | None => random_json(&mut rng, 4),
        };
        rng.next();
        match QuotaSnapshot::from_value(&value) {
            Ok(snapshot) => {
                assert_eq!(QuotaSnapshot::from_value(&snapshot.to_value()), Ok(snapshot));
                decoded += 1;
            }
            Err(error) => {
                assert!(!error.to_string().is_empty());
                refused += 1;
            }
        }
    }
    assert!(decoded > 0 && refused > 0, "{decoded} decoded, {refused} refused");
}

/// `clean_placed` never panics on any text and places: it refuses exactly
/// the places `is_place` does, cleans as `clean` does, and puts each place
/// where the text before it, cleaned as part of the whole, ends.
#[test]
fn cleaning_with_places_never_panics_and_keeps_each_place() {
    const PIECES: [&str; 9] = ["a", "é", "🦀", "\r", "\n", "\r\n", "\t", "\u{1}", "\u{fffc}"];
    let mut rng = XorShift::new(0x7e57_0a70);
    let (mut kept, mut refused) = (0usize, 0usize);
    for _ in 0..6000 {
        let text: String = (0..rng.below(12)).map(|_| PIECES[rng.below(PIECES.len())]).collect();
        let places: Vec<u64> = (0..rng.below(4))
            .map(|_| if rng.chance(20) { rng.next() } else { rng.below(text.len() + 2) as u64 })
            .collect();
        let bad = places.iter().copied().find(|at| !is_place(&text, *at));
        match clean_placed(&text, &places) {
            Ok((cleaned, moved)) => {
                assert_eq!((bad, &cleaned), (None, &clean(&text)));
                assert_eq!(moved.len(), places.len());
                for (at, moved) in places.iter().zip(moved) {
                    assert!(is_place(&cleaned, moved), "{text:?} {at} {moved}");
                    // As many characters before it as there were.
                    let (at, moved) = (*at as usize, moved as usize);
                    assert_eq!(text[..at].chars().count(), cleaned[..moved].chars().count(), "{text:?} {at}");
                }
                kept += 1;
            }
            Err(BadPlace { at }) => {
                assert_eq!(bad, Some(at));
                refused += 1;
            }
        }
    }
    assert!(kept > 0 && refused > 0, "{kept} kept, {refused} refused");
}

#[test]
fn the_decoder_never_panics_on_random_or_mutated_values() {
    let mut rng = XorShift::new(0x7e57_0001);
    let mut decoded = 0usize;
    let mut refused = 0usize;
    for _ in 0..6000 {
        let value = if rng.chance(3) {
            random_json(&mut rng, 4)
        } else {
            let mut value = event(&mut rng, 3).to_value();
            mutated(&mut rng, &mut value);
            value
        };
        match Event::from_value(&value) {
            Ok(event) => {
                // What decodes encodes and decodes to itself.
                assert_eq!(Event::from_value(&event.to_value()), Ok(event));
                decoded += 1;
            }
            Err(error) => {
                assert!(!error.to_string().is_empty());
                refused += 1;
            }
        }
    }
    assert!(
        decoded > 0 && refused > 0,
        "{decoded} decoded, {refused} refused"
    );
}

#[test]
fn the_fold_never_panics_and_a_refused_event_changes_nothing() {
    let mut rng = XorShift::new(0x7e57_0002);
    let mut applied = 0usize;
    let mut refused = 0usize;
    for _ in 0..300 {
        let mut transcript = random_transcript(&mut rng);
        for _ in 0..40 {
            let event = event(&mut rng, transcript.next_id().0);
            let before = transcript.clone();
            match transcript.apply(&event) {
                Ok(()) => applied += 1,
                Err(error) => {
                    assert_eq!(transcript, before, "{error}");
                    refused += 1;
                }
            }
            if rng.chance(8) {
                transcript.trim_to(rng.below(4096));
            }
            if rng.chance(6) {
                // A fetched page of arbitrary events, more or not.
                let page: Vec<Event> = (0..rng.below(5))
                    .map(|_| self::event(&mut rng, transcript.next_id().0.saturating_sub(4)))
                    .collect();
                let before = transcript.clone();
                match transcript.prepend(&page, rng.chance(2)) {
                    Ok(()) => applied += 1,
                    Err(error) => {
                        assert_eq!(transcript, before, "{error}");
                        refused += 1;
                    }
                }
            }
            let _ = transcript.activity();
        }
        // A replay holds the lists held, never one still pending.
        assert_eq!(
            {
                let mut rebuilt = Transcript::new();
                for event in transcript.replay() {
                    rebuilt.apply(&event).unwrap();
                }
                rebuilt
            },
            transcript.without_pending_lists()
        );
    }
    assert!(
        applied > 0 && refused > 0,
        "{applied} applied, {refused} refused"
    );
}

/// A list of commands long enough to page now and then.
fn long_commands(rng: &mut XorShift) -> Vec<SlashCommand> {
    (0..rng.below(80))
        .map(|n| SlashCommand {
            name: format!("c{n}"),
            description: long_text(rng, 0, 2048),
            hint: rng.chance(2).then(|| short_text(rng)),
            skill: None,
            sets: None,
            prefix: false,
        })
        .collect()
}

/// A list of options whose selects are long enough to split now and then.
fn long_options(rng: &mut XorShift) -> Vec<SessionOption> {
    (0..rng.below(5))
        .map(|n| {
            let mut option = session_option(rng);
            option.id = format!("o{n}");
            if let OptionControl::Select { choices, .. } = &mut option.kind {
                *choices = (0..rng.below(120))
                    .map(|c| OptionChoice {
                        value: format!("v{c}"),
                        name: short_text(rng),
                        description: Some(long_text(rng, 0, 1500)),
                        group: None,
                        efforts: None,
                        mode: None,
                    })
                    .collect();
            }
            option
        })
        .collect()
}

/// `agents-bounds-no-silent-loss`, decision 5: random long lists in their
/// pages fold whole on a server and on a copy fed live, a replay and a page
/// send them in the same pages, and pages dropped, repeated, swapped, or
/// with `more` renamed are refused with nothing changed.
#[test]
fn paged_lists_fold_whole_and_bad_pages_change_nothing() {
    let mut rng = XorShift::new(0x7e57_0b0d);
    let mut split = 0usize;
    for _ in 0..200 {
        let commands = long_commands(&mut rng);
        let options = long_options(&mut rng);
        let pages: Vec<Event> = command_pages(&commands).into_iter().chain(option_pages(&options)).collect();
        split += pages.iter().filter(|page| matches!(page, Event::Options { more: Some(_), .. })).count();
        let mut server = random_transcript(&mut rng);
        let mut copy = folded(&server.page(PAGE_BYTES));
        for page in &pages {
            assert_eq!(server.apply(page), Ok(()), "{page:?}");
            assert_eq!(copy.apply(page), Ok(()), "{page:?}");
        }
        assert_eq!(server.commands(), commands.as_slice());
        assert_eq!(server.options(), options.as_slice());
        assert!(!server.has_pending_list());
        assert_eq!(copy, server.suffix(held_from(&copy)));
        let lists = |events: Vec<Event>| -> Vec<Event> {
            events
                .into_iter()
                .filter(|event| matches!(event, Event::Commands { .. } | Event::Options { .. }))
                .collect()
        };
        let sent: Vec<Event> = pages
            .iter()
            // An empty list isn't replayed.
            .filter(|page| {
                !(matches!(page, Event::Commands { .. }) && server.commands().is_empty()
                    || matches!(page, Event::Options { .. }) && server.options().is_empty())
            })
            .cloned()
            .collect();
        assert_eq!(lists(server.replay()), sent);
        assert_eq!(lists(server.page(rng.below(PAGE_BYTES))), sent);
        // A page out of order is refused and changes nothing.
        let Some(at) = (!pages.is_empty()).then(|| rng.below(pages.len())) else {
            continue;
        };
        let mut broken = pages[at].clone();
        let renamed = if let Event::Options { more: Some(more), .. } = &mut broken {
            more.option.push('x');
            true
        } else {
            if let Event::Commands { page, .. } | Event::Options { page, .. } = &mut broken {
                page.index = page.index.wrapping_add(1 + rng.below(3) as u16);
            }
            false
        };
        let mut reader = Transcript::new();
        for page in &pages[..at] {
            reader.apply(page).unwrap();
        }
        let before = reader.clone();
        if reader.apply(&broken).is_err() {
            assert_eq!(reader, before);
        } else {
            // A page moved to a place that's a fresh start (index 0 after
            // wrapping) folds as a new list; a renamed `more` never does.
            assert!(!renamed, "{broken:?}");
        }
    }
    assert!(split > 0, "some selects split");
}

// The paging laws (OpenSpec change `agents-log-paging`, design decision 4),
// each over at least 1,000 random logs.

const LOGS: usize = 1200;

/// Budgets from nothing to past the log: 0, a random part of it,
/// `PAGE_BYTES` and the whole log.
fn budgets(rng: &mut XorShift, log: &Transcript) -> [usize; 4] {
    [
        0,
        1 + rng.below(log.encoded_len().max(1)),
        PAGE_BYTES,
        log.encoded_len() + 1,
    ]
}

/// A copy folded from `events`, which must fold.
fn folded(events: &[Event]) -> Transcript {
    let mut copy = Transcript::new();
    for event in events {
        assert_eq!(copy.apply(event), Ok(()), "{event:?}");
    }
    copy
}

/// Where a copy's held entries start, for [`Transcript::suffix`]: its
/// window's `from`, or the start of time when it holds everything.
fn held_from(copy: &Transcript) -> EntryId {
    copy.window().map_or(EntryId(0), |window| window.from)
}

/// Fetches back from the server until nothing more remains, folding each
/// page in front, with random budgets.
fn fetch_to_start(rng: &mut XorShift, server: &Transcript, copy: &mut Transcript) {
    while let Some(window) = copy.window() {
        let budget = budgets(rng, server)[rng.below(4)];
        let fetched = server.fetch(window.from, budget);
        assert_eq!(copy.prepend(&fetched.events, fetched.more), Ok(()));
        assert_eq!(copy, &server.suffix(held_from(copy)));
    }
}

#[test]
fn a_page_folds_to_the_logs_suffix_and_holds_what_it_must() {
    let mut rng = XorShift::new(0x7e57_0003);
    let mut paged = 0usize;
    let mut tools = 0usize;
    let mut listed = 0usize;
    let mut suggested = 0usize;
    let mut questions = 0usize;
    for _ in 0..LOGS {
        let log = random_transcript(&mut rng);
        for budget in budgets(&mut rng, &log) {
            let page = log.page(budget);
            let copy = folded(&page);
            let from = held_from(&copy);
            assert_eq!(copy, log.suffix(from));
            paged += usize::from(copy.window().is_some());
            // Every pending permission and waiting question
            // (`agents-form-elicitation`), the tool entry each names and the
            // newest entry are held.
            let mut lowest = None;
            for (id, entry) in log.entries() {
                if let Entry::Permission {
                    outcome: None,
                    call,
                    ..
                }
                | Entry::Question {
                    outcome: None,
                    call,
                    ..
                } = entry
                {
                    questions += usize::from(matches!(entry, Entry::Question { .. }));
                    assert!(copy.entry(id).is_some(), "pending permission or question {id}");
                    lowest = lowest.min(Some(id)).or(Some(id));
                    let tool = call.as_ref().and_then(|call| {
                        log.entries()
                            .take_while(|(before, _)| *before < id)
                            .filter(|(_, entry)| {
                                matches!(entry, Entry::Tool { call: own, .. } if own == call)
                            })
                            .last()
                            .map(|(tool, _)| tool)
                    });
                    if let Some(tool) = tool {
                        assert!(copy.entry(tool).is_some(), "permission {id}'s tool {tool}");
                        lowest = lowest.min(Some(tool));
                        tools += 1;
                    }
                }
            }
            assert_eq!(
                copy.entries().last().map(|(id, _)| id),
                log.entries().last().map(|(id, _)| id)
            );
            // The state events are all there (the equality above holds
            // them too), and the entries fit unless one alone or the
            // oldest pending permission pushed them past.
            assert_eq!(
                (copy.slot(), copy.turn(), copy.agent(), copy.conversation()),
                (log.slot(), log.turn(), log.agent(), log.conversation())
            );
            assert_eq!(
                (copy.commands(), copy.options(), copy.suggestion()),
                (log.commands(), log.options(), log.suggestion())
            );
            listed += usize::from(!log.commands().is_empty() && !log.options().is_empty());
            suggested += usize::from(paged_with_suggestion(&copy, log.suggestion()));
            if copy.encoded_len() > budget {
                assert!(
                    copy.entries().count() == 1 || copy.entries().next().map(|(id, _)| id) == lowest,
                    "a page past its budget of {budget}"
                );
            }
        }
    }
    assert!(paged > LOGS / 2, "only {paged} pages had a window");
    assert!(tools > LOGS / 20, "only {tools} pending permissions or questions named a tool entry");
    assert!(questions > LOGS / 20, "only {questions} pages were checked for a waiting question");
    assert!(listed > 0, "no paged log held both commands and options");
    // `agents-air-extensions`: a predicted prompt rides in pages that hold a
    // window too.
    assert!(suggested > LOGS / 20, "only {suggested} windowed pages held a suggestion");
}

/// Whether `copy` is a windowed page holding the log's predicted prompt.
fn paged_with_suggestion(copy: &Transcript, suggestion: Option<&str>) -> bool {
    copy.window().is_some() && suggestion.is_some() && copy.suggestion() == suggestion
}

#[test]
fn fetched_pages_folded_in_front_give_the_whole_log() {
    let mut rng = XorShift::new(0x7e57_0004);
    for _ in 0..LOGS {
        let log = random_transcript(&mut rng);
        let budget = budgets(&mut rng, &log)[rng.below(2)];
        let mut copy = folded(&log.page(budget));
        fetch_to_start(&mut rng, &log, &mut copy);
        assert_eq!(copy, log);
    }
}

#[test]
fn live_events_after_a_page_keep_the_copy_equal_to_the_servers_suffix() {
    let mut rng = XorShift::new(0x7e57_0005);
    for _ in 0..LOGS {
        let mut log = random_transcript(&mut rng);
        let budget = budgets(&mut rng, &log)[rng.below(2)];
        let mut copy = folded(&log.page(budget));
        let mut from = held_from(&copy);
        for _ in 0..rng.below(12) {
            // Now and then a clear (`agents-clear-rename`), through the
            // last entry as the server makes it.
            let event = if rng.chance(16) {
                let event = Event::Cleared {
                    through: EntryId(log.next_id().0.saturating_sub(1)),
                    listed: rng.chance(2),
                };
                assert_eq!(log.apply(&event), Ok(()));
                Some(event)
            } else {
                step(&mut rng, &mut log)
            };
            let Some(event) = event else {
                continue;
            };
            assert_eq!(copy.apply(&event), Ok(()), "{event:?}");
            // The floor moves only by a trim or a clear, and only by taking
            // the window.
            if matches!(event, Event::Trimmed { .. } | Event::Cleared { .. }) && held_from(&copy) != from {
                assert_eq!(copy.window(), None, "{event:?}");
                from = held_from(&copy);
            }
            assert_eq!(held_from(&copy), from, "{event:?}");
            assert_eq!(copy, log.suffix(held_from(&copy)), "{event:?}");
        }
        // A fetch after them returns the entries as the log holds them now.
        fetch_to_start(&mut rng, &log, &mut copy);
        assert_eq!(copy, log);
    }
}

/// A rewind from one of the log's kept entries, as the server makes it
/// (`agents-air-session-management`, decision 4), applied to it.
fn rewind_of(rng: &mut XorShift, log: &mut Transcript) -> Option<Event> {
    let ids: Vec<EntryId> = log.entries().map(|(id, _)| id).collect();
    let from = *ids.get(rng.below(ids.len()))?;
    let event = Event::Rewound { from };
    assert_eq!(log.apply(&event), Ok(()));
    Some(event)
}

/// A point set on or cleared from one of the log's user entries
/// (decision 3), applied to it.
fn pointed_of(rng: &mut XorShift, log: &mut Transcript) -> Option<Event> {
    let users: Vec<EntryId> = log
        .entries()
        .filter(|(_, entry)| matches!(entry, Entry::User { .. }))
        .map(|(id, _)| id)
        .collect();
    let id = *users.get(rng.below(users.len()))?;
    let event = Event::Pointed {
        id,
        point: point_of(rng.below(8)),
    };
    assert_eq!(log.apply(&event), Ok(()));
    Some(event)
}

/// `agents-air-session-management`, task 1.1: points and rewinds live
/// after a page keep the copy equal to the server's suffix, a rewind
/// below the window moving the window to the cut, and a fetch after them
/// gives the whole log; the log rebuilds from its replay, which holds
/// neither event.
#[test]
fn live_points_and_rewinds_after_a_page_keep_the_copy_equal_to_the_servers_suffix() {
    let mut rng = XorShift::new(0x7e57_0a15);
    let (mut rewinds, mut below, mut points) = (0usize, 0usize, 0usize);
    for _ in 0..LOGS {
        let mut log = random_transcript(&mut rng);
        let budget = budgets(&mut rng, &log)[rng.below(2)];
        let mut copy = folded(&log.page(budget));
        for _ in 0..rng.below(12) {
            let event = match rng.below(4) {
                0 => rewind_of(&mut rng, &mut log),
                1 => pointed_of(&mut rng, &mut log),
                _ => step(&mut rng, &mut log),
            };
            let Some(event) = event else {
                continue;
            };
            let window = copy.window();
            assert_eq!(copy.apply(&event), Ok(()), "{event:?}");
            match &event {
                Event::Rewound { from } => {
                    rewinds += 1;
                    below += usize::from(window.is_some_and(|window| *from < window.from));
                    assert_eq!(copy.next_id(), *from);
                    assert_eq!(log.next_id(), *from);
                }
                Event::Pointed { .. } => points += 1,
                Event::Added { .. }
                | Event::Appended { .. }
                | Event::Cited { .. }
                | Event::ToolChanged { .. }
                | Event::ToolItems { .. }
                | Event::ToolOutput { .. }
                | Event::Answered { .. }
                | Event::Replied { .. }
                | Event::Queue { .. }
                | Event::Turn { .. }
                | Event::AgentTurn { .. }
                | Event::Agent { .. }
                | Event::Conversation { .. }
                | Event::Trimmed { .. }
                | Event::Cleared { .. }
                | Event::Window { .. }
                | Event::Commands { .. }
                | Event::Options { .. }
                | Event::Plan { .. }
                | Event::PlanAppended { .. }
                | Event::PlanRemoved { .. }
                | Event::Revised { .. }
                | Event::Compacted { .. }
                | Event::Suggested { .. }
                | Event::Child { .. }
                | Event::Asked(_)
                | Event::AskSettled { .. }
                | Event::Cut { .. }
                | Event::SentLooked { .. }
                | Event::Task { .. }
                | Event::TaskRemoved { .. }
                | Event::Goal { .. }
                | Event::RemoteControl { .. }
                | Event::Rules { .. } => {}
            }
            assert_eq!(copy, log.suffix(held_from(&copy)), "{event:?}");
        }
        let replay = log.replay();
        assert!(
            !replay.iter().any(|event| matches!(event, Event::Pointed { .. } | Event::Rewound { .. })),
            "a replay carries points in its entries and needs no cut"
        );
        assert_eq!(folded(&replay), log);
        fetch_to_start(&mut rng, &log, &mut copy);
        assert_eq!(copy, log);
    }
    assert!(rewinds > 300 && below > 20 && points > 100, "{rewinds} {below} {points}");
}

/// Rewinds from anywhere near a paged copy's entries, on windows that name
/// as many earlier entries as the log keeps, fewer, or more (a page may
/// carry any window), with entries added after each cut: every rewind
/// folds or is refused leaving the copy as it was, and the copy always
/// rebuilds from its replay. It has a generator of its own, so the other
/// properties' sequences stay as they were.
#[test]
fn rewinds_on_any_window_keep_a_copy_that_rebuilds_from_its_replay() {
    let mut rng = XorShift::new(0x7e57_0a16);
    let (mut emptied, mut moved, mut unnamed) = (0usize, 0usize, 0usize);
    for _ in 0..LOGS {
        let log = random_transcript(&mut rng);
        let budget = budgets(&mut rng, &log)[rng.below(2)];
        let mut page = log.page(budget);
        for event in &mut page {
            if let Event::Window { earlier, .. } = event {
                *earlier = match rng.below(3) {
                    0 => *earlier,
                    1 => 1 + rng.below(*earlier as usize) as u64,
                    _ => *earlier + 1 + rng.below(3) as u64,
                };
            }
        }
        let mut copy = folded(&page);
        for _ in 0..rng.below(8) {
            let near = copy.window().map_or(copy.next_id().0, |window| window.from.0);
            let event = if rng.chance(3) {
                Event::Added {
                    id: copy.next_id(),
                    entry: entry(&mut rng),
                }
            } else {
                Event::Rewound {
                    from: EntryId(near.saturating_sub(4) + rng.below(8) as u64),
                }
            };
            let (before, window) = (copy.clone(), copy.window());
            match copy.apply(&event) {
                Ok(()) => {
                    if let (Event::Rewound { from }, Some(window)) = (&event, window)
                        && *from < window.from
                    {
                        if copy.window().is_some() {
                            moved += 1;
                        } else {
                            emptied += 1;
                        }
                    }
                }
                Err(error) => {
                    assert_eq!(copy, before, "{error}");
                    unnamed += usize::from(matches!(error, FoldError::RewindUnnamed { .. }));
                }
            }
            assert_eq!(folded(&copy.replay()), copy, "{event:?}");
        }
    }
    assert!(emptied > 20 && moved > 20 && unnamed > 20, "{emptied} {moved} {unnamed}");
}

#[test]
fn a_trim_between_fetches_never_makes_a_fold_error() {
    let mut rng = XorShift::new(0x7e57_0006);
    let mut raced = 0usize;
    for _ in 0..LOGS {
        let mut log = random_transcript(&mut rng);
        let mut copy = folded(&log.page(rng.below(log.encoded_len().max(1))));
        while let Some(window) = copy.window() {
            let budget = budgets(&mut rng, &log)[rng.below(3)];
            // Through the floor, past it, or anywhere below it.
            let limit = log.encoded_len() / (1 + rng.below(6));
            if rng.chance(2) {
                // The core handled the fetch first: its page arrives, then
                // the trim.
                let fetched = log.fetch(window.from, budget);
                assert_eq!(copy.prepend(&fetched.events, fetched.more), Ok(()));
                if let Some(trimmed) = log.trim_to(limit) {
                    assert_eq!(copy.apply(&trimmed), Ok(()));
                    raced += 1;
                }
            } else {
                // The trim came first: the fetch, sent before it, reads
                // the trimmed log.
                if let Some(trimmed) = log.trim_to(limit) {
                    assert_eq!(copy.apply(&trimmed), Ok(()));
                    raced += 1;
                }
                let fetched = log.fetch(window.from, budget);
                assert_eq!(copy.prepend(&fetched.events, fetched.more), Ok(()));
            }
            assert_eq!(copy, log.suffix(held_from(&copy)));
        }
        assert_eq!(copy, log);
    }
    assert!(raced > LOGS / 2, "only {raced} trims raced a fetch");
}

// The fold's clamps (OpenSpec change `agents-event-bounds`, design decision
// 6).

/// A string of [`CHARS`] of `least` bytes and up to `spread` more, or a
/// little past that.
fn long_text(rng: &mut XorShift, least: usize, spread: usize) -> String {
    let len = least + rng.below(spread);
    let piece: String = (0..16).map(|_| CHARS[rng.below(CHARS.len())]).collect();
    piece.repeat(len / piece.len().max(1) + 1)
}

/// A tool item now and then past every bound of its own: a long text, a
/// diff of many short lines with long paths, an output with a long command,
/// directory and signal name.
fn big_tool_item(rng: &mut XorShift) -> ToolItem {
    if rng.chance(2) {
        return tool_item(rng);
    }
    match rng.below(3) {
        0 => ToolItem::Text {
            text: long_text(rng, ITEM_LIMIT, ITEM_LIMIT),
            cut: rng.chance(4),
        },
        1 => {
            let line = DiffLine::Added("x".repeat(rng.below(3)));
            ToolItem::Diff(FileChange {
                op: if rng.chance(2) {
                    FileOp::Move {
                        from: long_text(rng, MAX_PATH, MAX_PATH),
                    }
                } else {
                    FileOp::Add
                },
                path: long_text(rng, 0, 3 * MAX_PATH),
                hunks: (0..1 + rng.below(3))
                    .map(|n| Hunk {
                        old_start: 1 + n as u32,
                        new_start: 1 + n as u32,
                        lines: vec![line.clone(); rng.below(20_000)],
                    })
                    .collect(),
                omitted: rng.below(3) as u32,
            })
        }
        _ => {
            let mut output = Output {
                command: Some(long_text(rng, 0, 2 * TEXT_CHUNK)),
                cwd: Some(long_text(rng, 0, 3 * MAX_PATH)),
                ..Output::default()
            };
            output.append(&output_text(rng));
            output.exit = Some(Exit::Signal {
                name: long_text(rng, 0, 4 * SIGNAL_RESERVE),
            });
            ToolItem::Output(output)
        }
    }
}

fn big_items(rng: &mut XorShift) -> Vec<ToolItem> {
    (0..rng.below(41)).map(|_| big_tool_item(rng)).collect()
}

fn big_locations(rng: &mut XorShift) -> Vec<Location> {
    (0..rng.below(41))
        .map(|_| Location {
            path: long_text(rng, 0, 3 * MAX_PATH),
            line: None,
        })
        .collect()
}

fn big_raw(rng: &mut XorShift) -> Option<String> {
    rng.chance(2)
        .then(|| long_text(rng, 0, 3 * RAW_LIMIT))
}

/// A tool entry's content, locations and raw values past their bounds, now
/// and then.
fn big_tool(rng: &mut XorShift) -> Entry {
    Entry::Tool {
        call: "call_1".into(),
        title: text(rng),
        kind: ToolKind::Edit,
        status: ToolStatus::InProgress,
        content: big_items(rng),
        more: rng.below(3) as u32,
        locations: big_locations(rng),
        input: big_raw(rng),
        result: big_raw(rng),
        hint: None,
        backgrounded: false,
    }
}

/// Whether a tool entry is within the tool content bounds; any other entry
/// is.
fn within_bounds(entry: &Entry) -> bool {
    let Entry::Tool {
        content,
        locations,
        input,
        result,
        ..
    } = entry
    else {
        return true;
    };
    let total: usize = content.iter().map(ToolItem::wire_len).sum();
    content.len() <= MAX_ITEMS
        && total <= CALL_LIMIT
        && content.iter().all(|item| {
            let mut bounded = item.clone();
            bounded.bound();
            bounded == *item
        })
        && locations.len() <= MAX_LOCATIONS
        && locations.iter().all(|location| location.path.len() <= MAX_PATH)
        && [input, result]
            .iter()
            .all(|raw| raw.as_ref().is_none_or(|raw| raw.len() <= RAW_LIMIT))
}

#[test]
fn the_fold_never_holds_tool_content_past_its_bounds() {
    let mut rng = XorShift::new(0xeb_0101);
    let mut clamped = 0usize;
    for _ in 0..60 {
        let mut transcript = Transcript::new();
        for _ in 0..12 {
            let next = transcript.next_id();
            let tool = transcript
                .entries()
                .filter(|(_, entry)| matches!(entry, Entry::Tool { .. }))
                .map(|(id, _)| id)
                .next_back();
            let event = match (rng.below(4), tool) {
                (0, _) | (_, None) => {
                    let entry = big_tool(&mut rng);
                    clamped += usize::from(!within_bounds(&entry));
                    Event::Added { id: next, entry }
                }
                (1, Some(id)) => Event::ToolChanged {
                    id,
                    title: None,
                    kind: None,
                    status: None,
                    locations: rng.chance(2).then(|| big_locations(&mut rng)),
                    input: rng.chance(2).then(|| big_raw(&mut rng)),
                    result: rng.chance(2).then(|| big_raw(&mut rng)),
                    more: None,
                    hint: None,
                    backgrounded: false,
                },
                (2, Some(id)) => {
                    let len = match transcript.entry(id) {
                        Some(Entry::Tool { content, .. }) => content.len(),
                        _ => 0,
                    };
                    Event::ToolItems {
                        id,
                        from: rng.below(len + 1) as u32,
                        items: big_items(&mut rng),
                    }
                }
                (_, Some(id)) => {
                    let output = match transcript.entry(id) {
                        Some(Entry::Tool { content, .. }) => content
                            .iter()
                            .position(|item| matches!(item, ToolItem::Output(_))),
                        _ => None,
                    };
                    let Some(item) = output else { continue };
                    Event::ToolOutput {
                        id,
                        item: item as u32,
                        text: output_text(&mut rng),
                        exit: Some(Exit::Signal {
                            name: long_text(&mut rng, 4 * SIGNAL_RESERVE, 1),
                        }),
                    }
                }
            };
            assert_eq!(transcript.apply(&event), Ok(()));
            for (id, entry) in transcript.entries() {
                assert!(within_bounds(entry), "entry {id} is past the bounds");
            }
        }
    }
    assert!(clamped > 20, "only {clamped} entries were past the bounds");
}

#[test]
fn clamping_is_the_identity_within_the_bounds_and_idempotent() {
    let mut rng = XorShift::new(0xeb_0102);
    let mut within = 0usize;
    for _ in 0..400 {
        let entry = if rng.chance(2) { big_tool(&mut rng) } else { entry(&mut rng) };
        let mut once = entry.clone();
        once.bound_tool();
        if within_bounds(&entry) {
            assert_eq!(once, entry, "a clamp changed an entry within the bounds");
            within += 1;
        }
        assert!(within_bounds(&once));
        let mut twice = once.clone();
        twice.bound_tool();
        assert_eq!(twice, once, "a clamped entry clamps to something else");
    }
    assert!(within > 50, "only {within} entries were within the bounds");
}

#[test]
fn folding_a_tool_calls_pieces_equals_folding_their_concatenation_past_the_bounds() {
    let mut rng = XorShift::new(0xeb_0103);
    for _ in 0..200 {
        let items = big_items(&mut rng);
        let header = Event::Added {
            id: EntryId(1),
            entry: Entry::tool("call_1".into(), "t".into(), ToolKind::Edit, ToolStatus::Pending),
        };
        let mut whole = Transcript::new();
        whole.apply(&header).unwrap();
        whole
            .apply(&Event::ToolItems {
                id: EntryId(1),
                from: 0,
                items: items.clone(),
            })
            .unwrap();
        let mut pieces = Transcript::new();
        pieces.apply(&header).unwrap();
        let mut rest = &items[..];
        while !rest.is_empty() {
            let (piece, after) = rest.split_at(1 + rng.below(rest.len()));
            let from = match pieces.entry(EntryId(1)) {
                Some(Entry::Tool { content, .. }) => content.len() as u32,
                _ => 0,
            };
            pieces
                .apply(&Event::ToolItems {
                    id: EntryId(1),
                    from,
                    items: piece.to_vec(),
                })
                .unwrap();
            rest = after;
        }
        assert_eq!(pieces, whole);
    }
}

/// The zone's use (OpenSpec change `agents-absorb-cost`, decision 6): an
/// output folded from `ToolOutput` events equals its first copy with the
/// same deltas appended through the public [`Output::append`], past the
/// limit, `omitted` and `partial` included.
#[test]
fn appending_through_the_public_append_matches_the_fold() {
    let mut rng = XorShift::new(0xab_5c05);
    for _ in 0..200 {
        let header = Event::Added {
            id: EntryId(1),
            entry: Entry::tool("call_1".into(), "t".into(), ToolKind::Execute, ToolStatus::InProgress),
        };
        let mut transcript = Transcript::new();
        transcript.apply(&header).unwrap();
        transcript
            .apply(&Event::ToolItems {
                id: EntryId(1),
                from: 0,
                items: vec![ToolItem::Output(Output::default())],
            })
            .unwrap();
        let mut copy: Option<Output> = None;
        let count = 1 + rng.below(4);
        for _ in 0..count {
            let text = long_text(&mut rng, 0, ITEM_LIMIT / 2);
            transcript
                .apply(&Event::ToolOutput {
                    id: EntryId(1),
                    item: 0,
                    text: text.clone(),
                    exit: None,
                })
                .unwrap();
            let Some(Entry::Tool { content, .. }) = transcript.entry(EntryId(1)) else {
                panic!("the tool entry")
            };
            let [ToolItem::Output(folded)] = &content[..] else {
                panic!("one output")
            };
            match &mut copy {
                // The zone's first copy is the item itself.
                None => copy = Some(folded.clone()),
                Some(own) => {
                    own.append(&text);
                    assert_eq!(own, folded);
                }
            }
        }
    }
}

/// A hunk value near 0 or `u32::MAX`, with random lines, decodes to a hunk
/// whose every line number fits, or is a decode error, never a panic.
#[test]
fn a_hunk_near_the_edges_decodes_numbered_within_u32_or_is_refused() {
    let mut rng = XorShift::new(0xeb_0104);
    let signs = [" a", "+b", "-c"];
    let (mut decoded, mut refused) = (0usize, 0usize);
    for _ in 0..3000 {
        let start = |rng: &mut XorShift| -> u64 {
            match rng.below(3) {
                0 => rng.below(3) as u64,
                1 => u64::from(u32::MAX) - rng.below(4) as u64,
                _ => 1 + rng.below(1000) as u64,
            }
        };
        let lines: Vec<&str> = (0..rng.below(6)).map(|_| signs[rng.below(3)]).collect();
        let value = json!({"event": "tool_items", "id": 1, "from": 0, "items": [{"item": "diff",
            "op": "add", "path": "/p", "hunks": [{"old_start": start(&mut rng),
            "new_start": start(&mut rng), "lines": lines}]}]});
        match Event::from_value(&value) {
            Ok(Event::ToolItems { items, .. }) => {
                let [ToolItem::Diff(change)] = &items[..] else {
                    panic!("not one diff")
                };
                for hunk in &change.hunks {
                    let (mut old, mut new) = (Some(hunk.old_start), Some(hunk.new_start));
                    assert!(hunk.old_start > 0 && hunk.new_start > 0);
                    for line in &hunk.lines {
                        let (o, n) = match line {
                            DiffLine::Context(_) => (true, true),
                            DiffLine::Removed(_) => (true, false),
                            DiffLine::Added(_) => (false, true),
                        };
                        if o {
                            assert!(old.is_some(), "an old line past u32::MAX");
                            old = old.and_then(|at| at.checked_add(1));
                        }
                        if n {
                            assert!(new.is_some(), "a new line past u32::MAX");
                            new = new.and_then(|at| at.checked_add(1));
                        }
                    }
                }
                decoded += 1;
            }
            Ok(other) => panic!("{other:?}"),
            Err(_) => refused += 1,
        }
    }
    assert!(decoded > 100 && refused > 100, "{decoded} decoded, {refused} refused");
}
