//! JetBrains' AIR extensions to ACP, read from a `_meta` value (OpenSpec
//! change `agents-air-extensions`, decision 3).
//!
//! claude-agent-acp sends these records only to a client that declares the
//! namespace in `initialize` (`v1::encode::AIR`). Each sits in
//! `_meta.jetbrains.air`, beside the namespace's `version`; the predicted
//! prompt alone is a root `_meta` key. Every reader takes the `_meta` value
//! a decoder holds and returns an [`AirRecord`]: absent, read, or present
//! but not readable (another version, or a shape it doesn't expect). What an
//! unreadable record does is the caller's, and always falls back to the
//! standard field.
//!
//! The readers check shapes, versions and the values of the enums Brindle
//! maps; the reducer cleans and bounds the strings, as it does the standard
//! fields'. Unknown keys are ignored. No reader panics or indexes
//! (`railway` R5).
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use brindle_transcript::{
    CALL_LIMIT, ChoiceEfforts, CompactionFacts, CompactionTrigger, Failure, FailureAction,
    FailureCategory, Goal, GoalAction, GoalStatus, MAX_PATH, MessagePhase, ModeKind, Severity,
    SkillMark, ToolHint,
};
use brindle_remote_protocol::client::RowState;
use brindle_remote_protocol::serde_json::{Map, Value};

use super::forms::{MessageForm, Recipient, Said};
use super::limits::{FIELD_LIMIT, MAX_CHILD_NAME, MAX_CHILD_TASK, MAX_SESSION_ID, MAX_SUGGESTION};

/// One AIR record as a reader found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AirRecord<T> {
    /// No namespace, or no such key in it.
    Absent,
    /// The namespace and the record of version 1, the record valid.
    Read(T),
    /// Present, but of another version or malformed.
    Unread { why: Unread },
}

/// Why a present record wasn't read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unread {
    /// The namespace's `version` isn't the integer 1.
    NamespaceVersion,
    /// The record's own `version` isn't the integer 1.
    RecordVersion,
    /// A shape the reader doesn't expect: `what` names the part.
    Malformed { what: &'static str },
}

impl<T> AirRecord<T> {
    fn malformed(what: &'static str) -> Self {
        Self::Unread {
            why: Unread::Malformed { what },
        }
    }

    /// The record when read; `None` when absent or unread.
    pub fn read(self) -> Option<T> {
        match self {
            Self::Read(value) => Some(value),
            Self::Absent | Self::Unread { .. } => None,
        }
    }
}

/// A permission request's presentation record (decision 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Presentation {
    pub title: String,
    pub description: Option<String>,
}

/// AIR's custom-answer mark on an elicitation's property (OpenSpec change
/// `agents-form-elicitation`, decision 2): the property is the free-text
/// answer of the select keyed `question`. Read by [`custom_answer`] from
/// either spelling, in either shape: Claude's object names the select
/// itself, Codex's `true` leaves it to the property's
/// `_meta.codex.questionId`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomAnswer {
    pub question: String,
}

/// The value of `key` in the AIR namespace of `meta`.
fn record<'a>(meta: &'a Value, key: &str) -> AirRecord<&'a Value> {
    let Some(air) = meta.get("jetbrains").and_then(|jetbrains| jetbrains.get("air")) else {
        return AirRecord::Absent;
    };
    let Some(air) = air.as_object() else {
        return AirRecord::malformed("namespace");
    };
    if air.get("version").and_then(Value::as_u64) != Some(1) {
        return AirRecord::Unread {
            why: Unread::NamespaceVersion,
        };
    }
    match air.get(key) {
        Some(value) => AirRecord::Read(value),
        None => AirRecord::Absent,
    }
}

/// The record at `key`, an object of its own `version` 1.
fn versioned<'a>(meta: &'a Value, key: &str, what: &'static str) -> AirRecord<&'a Map<String, Value>> {
    match record(meta, key) {
        AirRecord::Read(value) => match value.as_object() {
            Some(object) if object.get("version").and_then(Value::as_u64) == Some(1) => AirRecord::Read(object),
            Some(_) => AirRecord::Unread {
                why: Unread::RecordVersion,
            },
            None => AirRecord::malformed(what),
        },
        AirRecord::Absent => AirRecord::Absent,
        AirRecord::Unread { why } => AirRecord::Unread { why },
    }
}

/// An optional string field: absent or null is `None`, another type an error.
fn optional_string(object: &Map<String, Value>, key: &str) -> Result<Option<String>, ()> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(()),
    }
}

/// An optional count: a non-negative integer, or a non-negative finite
/// number rounded (`durationMs` is "a number").
fn optional_count(object: &Map<String, Value>, key: &str) -> Result<Option<u64>, ()> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => match (number.as_u64(), number.as_f64()) {
            (Some(count), _) => Ok(Some(count)),
            (None, Some(float)) if float.is_finite() && float >= 0.0 && float < u64::MAX as f64 => {
                Ok(Some(float.round() as u64))
            }
            (None, _) => Err(()),
        },
        Some(_) => Err(()),
    }
}

/// A `diff` item's Git patch (decision 5): `{version: 1, format:
/// "git_patch", text}`, its text.
pub fn diff_patch(meta: &Value) -> AirRecord<String> {
    match versioned(meta, "diffPatch", "diffPatch") {
        AirRecord::Read(patch) => {
            if patch.get("format").and_then(Value::as_str) != Some("git_patch") {
                return AirRecord::malformed("diffPatch format");
            }
            match patch.get("text").and_then(Value::as_str) {
                Some(text) => AirRecord::Read(text.to_owned()),
                None => AirRecord::malformed("diffPatch text"),
            }
        }
        AirRecord::Absent => AirRecord::Absent,
        AirRecord::Unread { why } => AirRecord::Unread { why },
    }
}

/// A permission request's presentation (decision 6): a title that isn't
/// blank, and an optional description. `defaultToNo` isn't kept.
pub fn permission(meta: &Value) -> AirRecord<Presentation> {
    match versioned(meta, "permission", "permission") {
        AirRecord::Read(record) => {
            let title = match record.get("title").and_then(Value::as_str) {
                Some(title) if !title.trim().is_empty() => title.to_owned(),
                Some(_) | None => return AirRecord::malformed("permission title"),
            };
            match optional_string(record, "description") {
                Ok(description) => AirRecord::Read(Presentation { title, description }),
                Err(()) => AirRecord::malformed("permission description"),
            }
        }
        AirRecord::Absent => AirRecord::Absent,
        AirRecord::Unread { why } => AirRecord::Unread { why },
    }
}

/// A config option's recommended value (decision 4).
pub fn recommended_value(meta: &Value) -> AirRecord<String> {
    match record(meta, "recommendedValue") {
        AirRecord::Read(Value::String(value)) => AirRecord::Read(value.clone()),
        AirRecord::Read(_) => AirRecord::malformed("recommendedValue"),
        AirRecord::Absent => AirRecord::Absent,
        AirRecord::Unread { why } => AirRecord::Unread { why },
    }
}

/// A model choice's reasoning efforts (decision 4): its values in the
/// agent's order and the one recommended, which must be among them.
pub fn reasoning_efforts(meta: &Value) -> AirRecord<ChoiceEfforts> {
    let object = match record(meta, "reasoningEfforts") {
        AirRecord::Read(Value::Object(object)) => object,
        AirRecord::Read(_) => return AirRecord::malformed("reasoningEfforts"),
        AirRecord::Absent => return AirRecord::Absent,
        AirRecord::Unread { why } => return AirRecord::Unread { why },
    };
    let Some(values) = object.get("values").and_then(Value::as_array) else {
        return AirRecord::malformed("reasoningEfforts values");
    };
    let Some(values) = values
        .iter()
        .map(|value| value.as_str().map(str::to_owned))
        .collect::<Option<Vec<String>>>()
    else {
        return AirRecord::malformed("reasoningEfforts values");
    };
    match object.get("recommended").and_then(Value::as_str) {
        Some(recommended) if values.iter().any(|value| value == recommended) => {
            AirRecord::Read(ChoiceEfforts {
                recommended: recommended.to_owned(),
                values,
            })
        }
        Some(_) | None => AirRecord::malformed("reasoningEfforts recommended"),
    }
}

/// A session failure record (decision 7). A missing required field, a
/// revision that isn't a positive integer or an unknown severity is
/// malformed; an unknown category is [`FailureCategory::Unknown`]; unknown
/// and repeated actions are left out, the agent's order kept.
pub fn session_failure(meta: &Value) -> AirRecord<Failure> {
    let object = match record(meta, "sessionFailure") {
        AirRecord::Read(Value::Object(object)) => object,
        AirRecord::Read(_) => return AirRecord::malformed("sessionFailure"),
        AirRecord::Absent => return AirRecord::Absent,
        AirRecord::Unread { why } => return AirRecord::Unread { why },
    };
    let incident = match object.get("id").and_then(Value::as_str) {
        Some(id) if !id.is_empty() => id.to_owned(),
        Some(_) | None => return AirRecord::malformed("sessionFailure id"),
    };
    let revision = match object.get("revision").and_then(Value::as_u64) {
        Some(revision) if revision > 0 => revision,
        Some(_) | None => return AirRecord::malformed("sessionFailure revision"),
    };
    let category = match object.get("category").and_then(Value::as_str) {
        Some("service") => FailureCategory::Service,
        Some("limit") => FailureCategory::Limit,
        Some("request") => FailureCategory::Request,
        Some("connection") => FailureCategory::Connection,
        Some(_) => FailureCategory::Unknown,
        None => return AirRecord::malformed("sessionFailure category"),
    };
    let severity = match object.get("severity").and_then(Value::as_str) {
        Some("warning") => Severity::Warning,
        Some("error") => Severity::Error,
        Some(_) | None => return AirRecord::malformed("sessionFailure severity"),
    };
    let Some(title) = object.get("title").and_then(Value::as_str) else {
        return AirRecord::malformed("sessionFailure title");
    };
    let (Ok(details), Ok(reason)) = (optional_string(object, "details"), optional_string(object, "reason"))
    else {
        return AirRecord::malformed("sessionFailure details");
    };
    let Some(offered) = object.get("actions").and_then(Value::as_array) else {
        return AirRecord::malformed("sessionFailure actions");
    };
    let mut actions = Vec::new();
    for action in offered {
        let action = match action.as_str() {
            Some("retry") => FailureAction::Retry,
            Some("login") => FailureAction::Login,
            Some("new_session") => FailureAction::NewSession,
            Some(_) | None => continue,
        };
        if !actions.contains(&action) {
            actions.push(action);
        }
    }
    AirRecord::Read(Failure {
        incident,
        revision,
        category,
        severity,
        title: title.to_owned(),
        details,
        reason,
        actions,
    })
}

/// A compaction's facts (decision 11): its trigger, the tokens before and
/// after, and how long it took, each optional.
pub fn context_compaction(meta: &Value) -> AirRecord<CompactionFacts> {
    match versioned(meta, "contextCompaction", "contextCompaction") {
        AirRecord::Read(record) => {
            let trigger = match record.get("trigger") {
                None | Some(Value::Null) => None,
                Some(Value::String(name)) => Some(match name.as_str() {
                    "manual" => CompactionTrigger::Manual,
                    "automatic" => CompactionTrigger::Automatic,
                    "idle" => CompactionTrigger::Idle,
                    _ => CompactionTrigger::Other { name: name.clone() },
                }),
                Some(_) => return AirRecord::malformed("contextCompaction trigger"),
            };
            match (
                optional_count(record, "preTokens"),
                optional_count(record, "postTokens"),
                optional_count(record, "durationMs"),
            ) {
                (Ok(before), Ok(after), Ok(took_ms)) => AirRecord::Read(CompactionFacts {
                    trigger,
                    before,
                    after,
                    took_ms,
                }),
                _ => AirRecord::malformed("contextCompaction counts"),
            }
        }
        AirRecord::Absent => AirRecord::Absent,
        AirRecord::Unread { why } => AirRecord::Unread { why },
    }
}

/// Whether a `session_info_update` ends a load's replay (decision 10): the
/// key `true`. `false` is as if absent.
pub fn load_replay_end(meta: &Value) -> AirRecord<()> {
    match record(meta, "loadReplayEnd") {
        AirRecord::Read(Value::Bool(true)) => AirRecord::Read(()),
        AirRecord::Read(Value::Bool(false)) | AirRecord::Absent => AirRecord::Absent,
        AirRecord::Read(_) => AirRecord::malformed("loadReplayEnd"),
        AirRecord::Unread { why } => AirRecord::Unread { why },
    }
}

/// The first of `texts` that isn't blank, cut at [`MAX_SUGGESTION`] at a
/// character boundary; `None` when every one is blank or there are none.
pub fn first_suggestion<'a>(texts: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let text = texts.into_iter().find(|text| !text.trim().is_empty())?;
    let mut cut = text.len().min(MAX_SUGGESTION);
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    Some(text[..cut].to_owned())
}

/// AIR's predicted prompt (decision 8): the root `_meta.promptSuggestions`
/// `{suggestions: [{text}]}`, not in the AIR namespace. `Read(None)` clears
/// (an empty list, or only blank texts); a suggestion without a text is
/// skipped.
pub fn prompt_suggestion(meta: &Value) -> AirRecord<Option<String>> {
    let Some(record) = meta.get("promptSuggestions") else {
        return AirRecord::Absent;
    };
    let Some(suggestions) = record.get("suggestions").and_then(Value::as_array) else {
        return AirRecord::malformed("promptSuggestions");
    };
    AirRecord::Read(first_suggestion(
        suggestions
            .iter()
            .filter_map(|suggestion| suggestion.get("text").and_then(Value::as_str)),
    ))
}

/// The server and tool of an MCP call's record, whole (OpenSpec change
/// `agents-mcp-server`, decision 8), whatever hint is beside it: unread when
/// either isn't a text.
pub fn mcp_call(meta: &Value) -> AirRecord<(String, String)> {
    match record(meta, "mcp") {
        AirRecord::Read(mcp) => {
            let text = |key: &str| mcp.get(key).and_then(Value::as_str).map(str::to_owned);
            text("server").zip(text("tool")).map_or(AirRecord::malformed("mcp"), AirRecord::Read)
        }
        AirRecord::Absent => AirRecord::Absent,
        AirRecord::Unread { why } => AirRecord::Unread { why },
    }
}

/// A tool call's hint (decision 9): a command's title, an MCP call's server
/// and tool, or a skill's name and path. A call is at most one; when more
/// than one is sent, the first of that order is taken.
pub fn tool_hint(meta: &Value) -> AirRecord<ToolHint> {
    match record(meta, "commandTitle") {
        AirRecord::Read(Value::String(description)) => {
            return AirRecord::Read(ToolHint::Command {
                description: description.clone(),
            });
        }
        AirRecord::Read(_) => return AirRecord::malformed("commandTitle"),
        AirRecord::Unread { why } => return AirRecord::Unread { why },
        AirRecord::Absent => {}
    }
    match record(meta, "mcp") {
        AirRecord::Read(mcp) => {
            return match (
                mcp.get("server").and_then(Value::as_str),
                mcp.get("tool").and_then(Value::as_str),
            ) {
                (Some(server), Some(tool)) => AirRecord::Read(ToolHint::Mcp {
                    server: server.to_owned(),
                    tool: tool.to_owned(),
                }),
                _ => AirRecord::malformed("mcp"),
            };
        }
        AirRecord::Unread { why } => return AirRecord::Unread { why },
        AirRecord::Absent => {}
    }
    match record(meta, "skill") {
        AirRecord::Read(Value::Object(skill)) => {
            return match (
                skill.get("name").and_then(Value::as_str),
                optional_string(skill, "path"),
            ) {
                (Some(name), Ok(path)) => AirRecord::Read(ToolHint::Skill {
                    name: name.to_owned(),
                    path,
                }),
                _ => AirRecord::malformed("skill"),
            };
        }
        AirRecord::Read(_) => return AirRecord::malformed("skill"),
        AirRecord::Unread { why } => return AirRecord::Unread { why },
        AirRecord::Absent => {}
    }
    // A subagent's call, an Agent or Task call or a spawn
    // (`agents-air-background-work`, decision 6): `subagent: true`.
    match record(meta, "subagent") {
        AirRecord::Read(Value::Bool(true)) => AirRecord::Read(ToolHint::Subagent),
        AirRecord::Read(Value::Bool(false)) | AirRecord::Absent => AirRecord::Absent,
        AirRecord::Read(_) => AirRecord::malformed("subagent"),
        AirRecord::Unread { why } => AirRecord::Unread { why },
    }
}

/// A session mode's kind (decision 9). An unknown kind is unread: the
/// enum has no catch-all, so the hint is left out.
pub fn mode_kind(meta: &Value) -> AirRecord<ModeKind> {
    match record(meta, "kind") {
        AirRecord::Read(Value::String(kind)) => match kind.as_str() {
            "standard" => AirRecord::Read(ModeKind::Standard),
            "plan" => AirRecord::Read(ModeKind::Plan),
            "auto_review" => AirRecord::Read(ModeKind::AutoReview),
            "full_access" => AirRecord::Read(ModeKind::FullAccess),
            _ => AirRecord::malformed("mode kind"),
        },
        AirRecord::Read(_) => AirRecord::malformed("mode kind"),
        AirRecord::Absent => AirRecord::Absent,
        AirRecord::Unread { why } => AirRecord::Unread { why },
    }
}

/// A slash command's skill mark (decision 9): `kind: "skill"` with its
/// `skillPath`. Another kind is no skill.
pub fn command_skill(meta: &Value) -> AirRecord<SkillMark> {
    match record(meta, "kind") {
        AirRecord::Read(Value::String(kind)) if kind == "skill" => match record(meta, "skillPath") {
            AirRecord::Read(Value::String(path)) => AirRecord::Read(SkillMark { path: path.clone() }),
            AirRecord::Read(_) | AirRecord::Absent => AirRecord::malformed("skillPath"),
            AirRecord::Unread { why } => AirRecord::Unread { why },
        },
        AirRecord::Read(Value::String(_)) | AirRecord::Absent => AirRecord::Absent,
        AirRecord::Read(_) => AirRecord::malformed("command kind"),
        AirRecord::Unread { why } => AirRecord::Unread { why },
    }
}

/// What a slash command does beside being sent (OpenSpec change
/// `agents-air-codex`, decision 5): set one of the session's options, or
/// stand in front of the prompt. The action's `presentation` isn't kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandAction {
    /// `setConfigOption`: set option `config` to `value`, or to `reset`
    /// when it already holds `value`.
    SetOption {
        config: String,
        value: String,
        reset: Option<String>,
    },
    /// `prefixPrompt`: the command is the start of a prompt.
    PrefixPrompt,
}

/// An agent message chunk's phase (`agents-air-codex`, decision 2):
/// `commentary` or `final_answer`; any other value is unread.
pub fn message_phase(meta: &Value) -> AirRecord<MessagePhase> {
    match record(meta, "phase") {
        AirRecord::Read(Value::String(phase)) => match phase.as_str() {
            "commentary" => AirRecord::Read(MessagePhase::Commentary),
            "final_answer" => AirRecord::Read(MessagePhase::FinalAnswer),
            _ => AirRecord::malformed("phase"),
        },
        AirRecord::Read(_) => AirRecord::malformed("phase"),
        AirRecord::Absent => AirRecord::Absent,
        AirRecord::Unread { why } => AirRecord::Unread { why },
    }
}

/// A slash command's action (`agents-air-codex`, decision 5): a
/// `setConfigOption` with its `configId` and `value` (strings) and an
/// optional `resetValue`, or a `prefixPrompt`. Another kind, or a
/// `setConfigOption` missing what it needs, is unread.
pub fn command_action(meta: &Value) -> AirRecord<CommandAction> {
    let object = match record(meta, "commandAction") {
        AirRecord::Read(Value::Object(object)) => object,
        AirRecord::Read(_) => return AirRecord::malformed("commandAction"),
        AirRecord::Absent => return AirRecord::Absent,
        AirRecord::Unread { why } => return AirRecord::Unread { why },
    };
    match object.get("kind").and_then(Value::as_str) {
        Some("setConfigOption") => {
            let config = object.get("configId").and_then(Value::as_str);
            let value = object.get("value").and_then(Value::as_str);
            match (config, value, optional_string(object, "resetValue")) {
                (Some(config), Some(value), Ok(reset)) => AirRecord::Read(CommandAction::SetOption {
                    config: config.to_owned(),
                    value: value.to_owned(),
                    reset,
                }),
                _ => AirRecord::malformed("setConfigOption"),
            }
        }
        Some("prefixPrompt") => AirRecord::Read(CommandAction::PrefixPrompt),
        Some(_) | None => AirRecord::malformed("commandAction kind"),
    }
}

/// A Markdown plan update's appended text (`agents-air-codex`, decision
/// 6): the update's `contentDelta`, a string.
pub fn plan_delta(meta: &Value) -> AirRecord<String> {
    match record(meta, "contentDelta") {
        AirRecord::Read(Value::String(text)) => AirRecord::Read(text.clone()),
        AirRecord::Read(_) => AirRecord::malformed("contentDelta"),
        AirRecord::Absent => AirRecord::Absent,
        AirRecord::Unread { why } => AirRecord::Unread { why },
    }
}

/// An elicitation property's custom-answer mark (`agents-form-elicitation`,
/// decision 2), from the property's own `meta`: the namespace's
/// `customAnswer`, else the root `_askUserQuestionCustomAnswer` released AIR
/// versions read. Either is Claude's object `{questionId, isCustomAnswer:
/// true}`, naming the select, or Codex's `true`, whose select is the
/// property's `_meta.codex.questionId`. A `true` with no `questionId` names
/// nothing, and like any other value is unread, which leaves the field
/// ordinary. Codex's `isOther` on the select and Claude's request-level
/// `customAnswerFields` say the same as the mark and aren't read.
pub fn custom_answer(meta: &Value) -> AirRecord<CustomAnswer> {
    let read = |mark: &Value| match mark {
        Value::Object(mark) => match (
            mark.get("questionId").and_then(Value::as_str),
            mark.get("isCustomAnswer"),
        ) {
            (Some(question), Some(Value::Bool(true))) if !question.is_empty() => {
                AirRecord::Read(CustomAnswer {
                    question: question.to_owned(),
                })
            }
            (Some(_) | None, _) => AirRecord::malformed("customAnswer"),
        },
        Value::Bool(true) => match meta
            .get("codex")
            .and_then(|codex| codex.get("questionId"))
            .and_then(Value::as_str)
        {
            Some(question) if !question.is_empty() => AirRecord::Read(CustomAnswer {
                question: question.to_owned(),
            }),
            Some(_) | None => AirRecord::malformed("customAnswer questionId"),
        },
        Value::Null | Value::Bool(false) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            AirRecord::malformed("customAnswer")
        }
    };
    let namespaced = match record(meta, "customAnswer") {
        AirRecord::Read(mark) => match read(mark) {
            AirRecord::Read(answer) => return AirRecord::Read(answer),
            unread @ (AirRecord::Absent | AirRecord::Unread { .. }) => unread,
        },
        AirRecord::Absent => AirRecord::Absent,
        AirRecord::Unread { why } => AirRecord::Unread { why },
    };
    match meta.get("_askUserQuestionCustomAnswer") {
        Some(mark) => read(mark),
        None => namespaced,
    }
}

/// What an agent declares of AIR's session management (OpenSpec change
/// `agents-air-session-management`, decision 2): its conversation index,
/// archive and rename (each only with the index, as both adapters' docs
/// say), and rewind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AgentAir {
    pub index: bool,
    pub archive: bool,
    pub rename: bool,
    pub rewind: bool,
    /// The goal's control (OpenSpec change `agents-air-background-work`,
    /// decision 12), when the agent advertises one.
    pub goal: Option<GoalControl>,
}

/// Which goal actions the agent takes through `_session/goal`
/// (`agents-air-background-work`, decision 12). `set` is read and not
/// kept: Brindle sets a goal by the `/goal` prompt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GoalControl {
    pub pause: bool,
    pub resume: bool,
    pub clear: bool,
}

impl GoalControl {
    /// Whether the agent advertised `action`.
    pub fn offers(self, action: GoalAction) -> bool {
        match action {
            GoalAction::Pause => self.pause,
            GoalAction::Resume => self.resume,
            GoalAction::Clear => self.clear,
        }
    }

    /// The advertised actions, in [`GoalAction::ALL`]'s order: what a
    /// transcript `Goal` carries.
    pub fn actions(self) -> Vec<GoalAction> {
        GoalAction::ALL.into_iter().filter(|action| self.offers(*action)).collect()
    }
}

/// What `initialize`'s answer declares in its own `_meta` (beside
/// `agentCapabilities`, not inside it): the namespace's `capabilities`, a
/// list of strings, at version 1, and its goal control ([`goal_control`]).
/// No namespace, another version, or a list that isn't one of strings
/// reads as all false (`railway R5`).
pub fn agent_capabilities(meta: &Value) -> AgentAir {
    let goal = goal_control(meta);
    let AirRecord::Read(Value::Array(names)) = record(meta, "capabilities") else {
        return AgentAir { goal, ..AgentAir::default() };
    };
    let mut declared = Vec::with_capacity(names.len());
    for name in names {
        let Some(name) = name.as_str() else {
            return AgentAir { goal, ..AgentAir::default() };
        };
        declared.push(name);
    }
    let has = |name: &str| declared.contains(&name);
    let index = has("sessionIndex");
    AgentAir {
        index,
        archive: index && has("sessionArchive"),
        rename: index && has("sessionRename"),
        rewind: has("sessionRewind"),
        goal,
    }
}

/// The namespace's `goal {version: 1, controlMethod: "_session/goal",
/// actions}` (`agents-air-background-work`, decision 12): the actions
/// Brindle sends, of those named. Another version or method, or a list
/// that isn't one of strings, is no control; an unknown action is
/// skipped.
pub fn goal_control(meta: &Value) -> Option<GoalControl> {
    let AirRecord::Read(goal) = versioned(meta, "goal", "goal") else {
        return None;
    };
    if goal.get("controlMethod").and_then(Value::as_str) != Some("_session/goal") {
        return None;
    }
    let mut control = GoalControl::default();
    for name in goal.get("actions")?.as_array()? {
        match GoalAction::named(name.as_str()?) {
            Some(GoalAction::Pause) => control.pause = true,
            Some(GoalAction::Resume) => control.resume = true,
            Some(GoalAction::Clear) => control.clear = true,
            None => {}
        }
    }
    Some(control)
}

/// A goal snapshot as read (`agents-air-background-work`, decision 12):
/// the goal, its `actions` left for the reducer to fill from the agent's
/// [`GoalControl`], and Codex's `updatedAt` (milliseconds since the
/// epoch), which orders snapshots and isn't kept on the transcript. Not
/// yet bounded or cleaned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoalSnapshot {
    pub goal: Goal,
    pub updated: Option<u64>,
}

/// `session_info_update`'s `goal` in the namespace: `null` is
/// `Read(None)`, a goal cleared; an object with a non-empty `objective`
/// and a status Brindle knows is the goal, with Codex's `tokensUsed`,
/// `tokenBudget`, `timeUsedSeconds` and `updatedAt` when sent. Anything
/// else is unread, and changes nothing.
pub fn goal_snapshot(meta: &Value) -> AirRecord<Option<GoalSnapshot>> {
    let goal = match record(meta, "goal") {
        AirRecord::Read(Value::Null) => return AirRecord::Read(None),
        AirRecord::Read(Value::Object(goal)) => goal,
        AirRecord::Read(_) => return AirRecord::malformed("goal"),
        AirRecord::Absent => return AirRecord::Absent,
        AirRecord::Unread { why } => return AirRecord::Unread { why },
    };
    let Some(objective) = goal.get("objective").and_then(Value::as_str).filter(|text| !text.is_empty()) else {
        return AirRecord::malformed("goal objective");
    };
    let status = match goal.get("status").and_then(Value::as_str) {
        Some("active") => GoalStatus::Active,
        Some("paused") => GoalStatus::Paused,
        Some("blocked") => GoalStatus::Blocked,
        Some("limited") => GoalStatus::Limited,
        Some("complete") => GoalStatus::Complete,
        Some(_) | None => return AirRecord::malformed("goal status"),
    };
    let (Ok(tokens), Ok(budget), Ok(seconds), Ok(updated)) = (
        optional_count(goal, "tokensUsed"),
        optional_count(goal, "tokenBudget"),
        optional_count(goal, "timeUsedSeconds"),
        optional_count(goal, "updatedAt"),
    ) else {
        return AirRecord::malformed("goal figures");
    };
    AirRecord::Read(Some(GoalSnapshot {
        goal: Goal {
            objective: objective.to_owned(),
            status,
            tokens,
            budget,
            seconds,
            actions: Vec::new(),
        },
        updated,
    }))
}

/// A tool call's `asyncTasks.backgrounded` (`agents-air-background-work`,
/// decision 7): `Read(true)` when the call went to the background. An
/// object without the key reads false; another shape is unread. Claude
/// and Codex both send it in a namespace with no `version` (B1, B10), so
/// a namespace without one is read as version 1; another version isn't.
pub fn backgrounded(meta: &Value) -> AirRecord<bool> {
    let unversioned = meta
        .get("jetbrains")
        .and_then(|jetbrains| jetbrains.get("air"))
        .and_then(Value::as_object)
        .filter(|air| !air.contains_key("version"));
    let marker = match unversioned {
        Some(air) => air.get("asyncTasks").map_or(AirRecord::Absent, AirRecord::Read),
        None => record(meta, "asyncTasks"),
    };
    match marker {
        AirRecord::Read(Value::Object(tasks)) => match tasks.get("backgrounded") {
            None | Some(Value::Null) => AirRecord::Read(false),
            Some(Value::Bool(backgrounded)) => AirRecord::Read(*backgrounded),
            Some(_) => AirRecord::malformed("asyncTasks backgrounded"),
        },
        AirRecord::Read(_) => AirRecord::malformed("asyncTasks"),
        AirRecord::Absent => AirRecord::Absent,
        AirRecord::Unread { why } => AirRecord::Unread { why },
    }
}

/// The tool call that launched the child session an update came from:
/// Claude's `_meta.claudeCode.parentToolUseId`, outside the AIR namespace
/// (`agents-air-background-work`, decision 4). Kept only whole: a
/// non-empty id of at most `CALL_LIMIT` bytes with no control character,
/// since a cut one would name another call.
pub fn parent_tool_use(meta: &Value) -> Option<String> {
    meta.get("claudeCode")?
        .get("parentToolUseId")?
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= CALL_LIMIT && !id.chars().any(char::is_control))
        .map(str::to_owned)
}

/// Whether a call is of Claude's SendMessage tool, by its
/// `_meta.claudeCode.toolName` alone (OpenSpec change
/// `agents-messaged-line-from-call`): never by its title.
pub fn sends_message(meta: &Value) -> bool {
    meta.get("claudeCode").and_then(|code| code.get("toolName")).and_then(Value::as_str) == Some("SendMessage")
}

/// What a call's raw input sends to a subagent as SendMessage's does (its
/// decision 2): its `message`, and whom it is to, `to` or else `recipient`,
/// kept whole: a name when `recipient_kind` is `name` or isn't there, the
/// subagent's session id when it is `agent`. Claude opens the call with no
/// input or an empty one, which says nothing yet; the two at odds, another
/// kind, one that is no name or id, or no message is an input that doesn't
/// read. The text is kept a little past the reducer's bound, so a huge one
/// costs no more.
pub fn message(raw_input: &Value) -> Said<MessageForm> {
    let fields = match raw_input {
        Value::Null => return Said::Nothing,
        Value::Object(fields) if fields.is_empty() => return Said::Nothing,
        Value::Object(fields) => fields,
        Value::String(_) | Value::Array(_) | Value::Bool(_) | Value::Number(_) => return Said::Unreadable,
    };
    let to = match (fields.get("to"), fields.get("recipient")) {
        (Some(to), Some(recipient)) if to != recipient => return Said::Unreadable,
        (Some(to), _) | (None, Some(to)) => to,
        (None, None) => return Said::Unreadable,
    };
    let whole = |limit: usize| {
        to.as_str()
            .filter(|to| !to.is_empty() && to.len() <= limit && !to.chars().any(char::is_control))
            .map(str::to_owned)
    };
    let to = match fields.get("recipient_kind") {
        None | Some(Value::Null) => whole(MAX_CHILD_NAME).map(Recipient::Name),
        Some(kind) => match kind.as_str() {
            Some("name") => whole(MAX_CHILD_NAME).map(Recipient::Name),
            Some("agent") => whole(MAX_SESSION_ID).map(Recipient::Session),
            Some(_) | None => None,
        },
    };
    match (to, fields.get("message").and_then(Value::as_str)) {
        (Some(to), Some(text)) => Said::Is(MessageForm {
            to,
            text: text.get(..text.floor_char_boundary(MAX_CHILD_TASK + 4)).unwrap_or(text).to_owned(),
        }),
        (Some(_) | None, _) => Said::Unreadable,
    }
}

/// ExitPlanMode's plan file, from the call's raw input's `planFilePath`
/// (`agents-air-background-work`, decision 11): a non-empty path of at
/// most `MAX_PATH` bytes, kept whole, since a cut one would name another
/// file. Whether it is absolute is the reducer's to check.
pub fn plan_file(raw_input: &Value) -> Option<String> {
    raw_input
        .get("planFilePath")?
        .as_str()
        .filter(|path| !path.is_empty() && path.len() <= MAX_PATH)
        .map(str::to_owned)
}

/// What a listed conversation's AIR record says (decision 8): whether it is
/// archived, its state, and when it was last prompted, in the agent's
/// text. Not yet bounded or cleaned.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListRow {
    pub archived: bool,
    /// `None` when the row has none, or one Brindle doesn't know.
    pub state: Option<RowState>,
    pub prompted: Option<String>,
}

/// A `session/list` row's record: the namespace's own `archived`, `state`
/// and `lastPromptAt`, at version 1 (the row's other keys, `model`, `cost`,
/// `lastTurnEndedAt` and the rest, aren't read). An unknown state is left
/// out; a field of another type makes the record unread, and the row keeps
/// its standard fields.
pub fn list_row(meta: &Value) -> AirRecord<ListRow> {
    let Some(air) = meta.get("jetbrains").and_then(|jetbrains| jetbrains.get("air")) else {
        return AirRecord::Absent;
    };
    let Some(air) = air.as_object() else {
        return AirRecord::malformed("namespace");
    };
    if air.get("version").and_then(Value::as_u64) != Some(1) {
        return AirRecord::Unread {
            why: Unread::NamespaceVersion,
        };
    }
    let archived = match air.get("archived") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(archived)) => *archived,
        Some(_) => return AirRecord::malformed("archived"),
    };
    let state = match optional_string(air, "state") {
        Ok(state) => state.as_deref().and_then(row_state),
        Err(()) => return AirRecord::malformed("state"),
    };
    let Ok(prompted) = optional_string(air, "lastPromptAt") else {
        return AirRecord::malformed("lastPromptAt");
    };
    AirRecord::Read(ListRow {
        archived,
        state,
        prompted,
    })
}

/// A row's `state`, by AIR's names; any other is unknown.
fn row_state(name: &str) -> Option<RowState> {
    match name {
        "running" => Some(RowState::Running),
        "idle" => Some(RowState::Idle),
        "requires_action" => Some(RowState::NeedsInput),
        "reviewing" => Some(RowState::Reviewing),
        "error" => Some(RowState::Failed),
        _ => None,
    }
}

/// `_session/rewind`'s answer (decision 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RewindAnswer {
    Rewound,
    Refused(RewindRefusal),
}

/// Why the agent didn't rewind, by the adapters' reasons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RewindRefusal {
    Busy,
    BackgroundWork,
    BeforeCompaction,
    ProviderRefused,
    PersistFailed,
    /// A reason Brindle doesn't know, kept at most `FIELD_LIMIT` long (cut
    /// at a character), or why the answer couldn't be read. Not yet
    /// cleaned.
    Other { reason: String },
}

/// The words of an answer that is neither shape.
pub const UNREAD_REWIND: &str = "the agent's answer couldn't be read";

/// `_session/rewind`'s result: `{"rewound": true}`, or `{"rewound": false,
/// "reason": …}`. Anything else is refused, never a rewind: an unreadable
/// answer as [`UNREAD_REWIND`], a refusal without a string reason too.
pub fn rewind_answer(value: &Value) -> RewindAnswer {
    let unread = || {
        RewindAnswer::Refused(RewindRefusal::Other {
            reason: UNREAD_REWIND.to_owned(),
        })
    };
    match (value.get("rewound"), value.get("reason").and_then(Value::as_str)) {
        (Some(Value::Bool(true)), _) => RewindAnswer::Rewound,
        (Some(Value::Bool(false)), Some(reason)) => RewindAnswer::Refused(match reason {
            "busy" => RewindRefusal::Busy,
            "backgroundWork" => RewindRefusal::BackgroundWork,
            "beforeCompaction" => RewindRefusal::BeforeCompaction,
            "providerRefused" => RewindRefusal::ProviderRefused,
            "persistFailed" => RewindRefusal::PersistFailed,
            "" => return unread(),
            other => RewindRefusal::Other {
                reason: other[..other.floor_char_boundary(FIELD_LIMIT)].to_owned(),
            },
        }),
        // `false` without a reason, another `rewound`, or none.
        (Some(_) | None, _) => unread(),
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{self, json};

    use super::*;

    /// `_meta` with the AIR namespace of version 1 holding `record`'s keys.
    fn air(record: Value) -> Value {
        let mut namespace = json!({"version": 1, "future": {"x": 1}});
        if let (Some(namespace), Value::Object(record)) = (namespace.as_object_mut(), record) {
            namespace.extend(record);
        }
        json!({"jetbrains": {"air": namespace, "other": 1}, "claudeCode": {"toolName": "Bash"}})
    }

    /// The same namespace of version 2.
    fn air_v2(record: Value) -> Value {
        let mut meta = air(record);
        meta["jetbrains"]["air"]["version"] = json!(2);
        meta
    }

    const NAMESPACE: AirRecord<()> = AirRecord::Unread {
        why: Unread::NamespaceVersion,
    };

    fn why<T>(record: AirRecord<T>) -> AirRecord<()> {
        match record {
            AirRecord::Absent => AirRecord::Absent,
            AirRecord::Read(_) => AirRecord::Read(()),
            AirRecord::Unread { why } => AirRecord::Unread { why },
        }
    }

    fn malformed<T>(record: AirRecord<T>) -> bool {
        matches!(record, AirRecord::Unread { why: Unread::Malformed { .. } })
    }

    #[test]
    fn the_namespace_is_read_only_at_version_1() {
        let patch = json!({"diffPatch": {"version": 1, "format": "git_patch", "text": "p"}});
        assert_eq!(diff_patch(&air(patch.clone())), AirRecord::Read("p".into()));
        assert_eq!(why(diff_patch(&air_v2(patch.clone()))), NAMESPACE);
        let mut no_version = air(patch.clone());
        no_version["jetbrains"]["air"].as_object_mut().map(|air| air.remove("version"));
        assert_eq!(why(diff_patch(&no_version)), NAMESPACE);
        let mut string_version = air(patch);
        string_version["jetbrains"]["air"]["version"] = json!("1");
        assert_eq!(why(diff_patch(&string_version)), NAMESPACE);
        assert_eq!(diff_patch(&json!({})), AirRecord::Absent);
        assert_eq!(diff_patch(&json!({"jetbrains": {}})), AirRecord::Absent);
        assert_eq!(diff_patch(&Value::Null), AirRecord::Absent);
        assert!(malformed(diff_patch(&json!({"jetbrains": {"air": [1]}}))));
        assert_eq!(diff_patch(&air(json!({}))), AirRecord::Absent);
    }

    #[test]
    fn a_diff_patch_needs_its_version_format_and_text() {
        let read = |record: Value| diff_patch(&air(json!({"diffPatch": record})));
        assert_eq!(
            read(json!({"version": 1, "format": "git_patch", "text": "diff --git", "extra": true})),
            AirRecord::Read("diff --git".into())
        );
        assert_eq!(
            why(read(json!({"version": 2, "format": "git_patch", "text": ""}))),
            AirRecord::Unread {
                why: Unread::RecordVersion
            }
        );
        assert!(malformed(read(json!({"version": 1, "format": "unified", "text": ""}))));
        assert!(malformed(read(json!({"version": 1, "format": "git_patch"}))));
        assert!(malformed(read(json!("patch"))));
        assert_eq!(why(diff_patch(&air_v2(json!({"diffPatch": {}})))), NAMESPACE);
    }

    #[test]
    fn a_permission_presentation_has_a_title_and_maybe_a_description() {
        let read = |record: Value| permission(&air(json!({"permission": record})));
        assert_eq!(
            read(json!({"version": 1, "title": "Ready to code?", "defaultToNo": true, "new": 1})),
            AirRecord::Read(Presentation {
                title: "Ready to code?".into(),
                description: None
            })
        );
        assert_eq!(
            read(json!({"version": 1, "title": "Edit a", "description": "Reason: b"})),
            AirRecord::Read(Presentation {
                title: "Edit a".into(),
                description: Some("Reason: b".into())
            })
        );
        assert_eq!(
            why(read(json!({"version": 2, "title": "t"}))),
            AirRecord::Unread {
                why: Unread::RecordVersion
            }
        );
        assert!(malformed(read(json!({"version": 1, "title": "  "}))));
        assert!(malformed(read(json!({"version": 1}))));
        assert!(malformed(read(json!({"version": 1, "title": "t", "description": 3}))));
        assert_eq!(why(permission(&air_v2(json!({"permission": {}})))), NAMESPACE);
    }

    #[test]
    fn a_recommended_value_is_a_string() {
        assert_eq!(
            recommended_value(&air(json!({"recommendedValue": "opus"}))),
            AirRecord::Read("opus".into())
        );
        assert!(malformed(recommended_value(&air(json!({"recommendedValue": 1})))));
        assert_eq!(why(recommended_value(&air_v2(json!({"recommendedValue": "opus"})))), NAMESPACE);
        assert_eq!(recommended_value(&air(json!({}))), AirRecord::Absent);
    }

    #[test]
    fn reasoning_efforts_recommend_one_of_their_values() {
        let read = |record: Value| reasoning_efforts(&air(json!({"reasoningEfforts": record})));
        assert_eq!(
            read(json!({"values": ["low", "medium", "high"], "recommended": "medium", "x": 0})),
            AirRecord::Read(ChoiceEfforts {
                values: vec!["low".into(), "medium".into(), "high".into()],
                recommended: "medium".into()
            })
        );
        assert!(malformed(read(json!({"values": ["low"], "recommended": "medium"}))));
        assert!(malformed(read(json!({"values": ["low", 2], "recommended": "low"}))));
        assert!(malformed(read(json!({"recommended": "low"}))));
        assert!(malformed(read(json!([]))));
        assert_eq!(
            why(reasoning_efforts(&air_v2(json!({"reasoningEfforts": {"values": ["a"], "recommended": "a"}})))),
            NAMESPACE
        );
    }

    fn failure_record() -> Value {
        json!({
            "id": "turn-1:rate_limit",
            "revision": 2,
            "category": "limit",
            "severity": "error",
            "title": "You've hit your limit",
            "details": "Resets at 5pm",
            "reason": "rate_limit",
            "actions": ["retry", "teleport", "retry", "new_session", 3, "login"],
            "later": {"x": 1}
        })
    }

    #[test]
    fn a_session_failure_is_read_with_its_actions_filtered() {
        assert_eq!(
            session_failure(&air(json!({"sessionFailure": failure_record()}))),
            AirRecord::Read(Failure {
                incident: "turn-1:rate_limit".into(),
                revision: 2,
                category: FailureCategory::Limit,
                severity: Severity::Error,
                title: "You've hit your limit".into(),
                details: Some("Resets at 5pm".into()),
                reason: Some("rate_limit".into()),
                actions: vec![FailureAction::Retry, FailureAction::NewSession, FailureAction::Login],
            })
        );
        let mut unknown = failure_record();
        unknown["category"] = json!("quota");
        unknown["severity"] = json!("warning");
        if let Some(record) = unknown.as_object_mut() {
            record.remove("details");
            record.remove("reason");
        }
        let Some(read) = session_failure(&air(json!({"sessionFailure": unknown}))).read() else {
            panic!("an unknown category reads");
        };
        assert_eq!(
            (read.category, read.severity, read.details, read.reason),
            (FailureCategory::Unknown, Severity::Warning, None, None)
        );
        assert_eq!(why(session_failure(&air_v2(json!({"sessionFailure": failure_record()})))), NAMESPACE);
    }

    #[test]
    fn a_session_failure_missing_what_it_needs_is_unread() {
        let broken: [(&str, Value); 9] = [
            ("id", json!("")),
            ("id", Value::Null),
            ("revision", json!(0)),
            ("revision", json!(-1)),
            ("revision", json!(1.5)),
            ("severity", json!("fatal")),
            ("title", json!(1)),
            ("details", json!(["x"])),
            ("actions", json!("retry")),
        ];
        for (key, value) in broken {
            let mut record = failure_record();
            record[key] = value.clone();
            assert!(malformed(session_failure(&air(json!({"sessionFailure": record})))), "{key}: {value}");
        }
        for key in ["id", "revision", "category", "severity", "title", "actions"] {
            let mut record = failure_record();
            record.as_object_mut().map(|record| record.remove(key));
            assert!(malformed(session_failure(&air(json!({"sessionFailure": record})))), "no {key}");
        }
        assert!(malformed(session_failure(&air(json!({"sessionFailure": "error"})))));
    }

    #[test]
    fn compaction_facts_are_each_optional() {
        let read = |record: Value| context_compaction(&air(json!({"contextCompaction": record})));
        assert_eq!(read(json!({"version": 1})), AirRecord::Read(CompactionFacts::default()));
        assert_eq!(
            read(json!({"version": 1, "trigger": "manual", "preTokens": 46657, "postTokens": 15585, "durationMs": 5432.4, "error": "x"})),
            AirRecord::Read(CompactionFacts {
                trigger: Some(CompactionTrigger::Manual),
                before: Some(46657),
                after: Some(15585),
                took_ms: Some(5432),
            })
        );
        assert_eq!(
            read(json!({"version": 1, "trigger": "scheduled"})).read().and_then(|facts| facts.trigger),
            Some(CompactionTrigger::Other {
                name: "scheduled".into()
            })
        );
        assert_eq!(
            why(read(json!({"version": 2, "trigger": "manual"}))),
            AirRecord::Unread {
                why: Unread::RecordVersion
            }
        );
        assert!(malformed(read(json!({"version": 1, "preTokens": -3}))));
        assert!(malformed(read(json!({"version": 1, "durationMs": "5 s"}))));
        assert!(malformed(read(json!({"version": 1, "trigger": 1}))));
        assert_eq!(why(context_compaction(&air_v2(json!({"contextCompaction": {"version": 1}})))), NAMESPACE);
    }

    #[test]
    fn the_replay_ends_only_on_true() {
        assert_eq!(load_replay_end(&air(json!({"loadReplayEnd": true}))), AirRecord::Read(()));
        assert_eq!(load_replay_end(&air(json!({"loadReplayEnd": false}))), AirRecord::Absent);
        assert_eq!(load_replay_end(&air(json!({}))), AirRecord::Absent);
        assert!(malformed(load_replay_end(&air(json!({"loadReplayEnd": "yes"})))));
        assert_eq!(load_replay_end(&air_v2(json!({"loadReplayEnd": true}))), NAMESPACE);
    }

    #[test]
    fn the_predicted_prompt_is_the_first_text_not_blank() {
        let read = |record: Value| prompt_suggestion(&json!({"promptSuggestions": record, "other": 1}));
        assert_eq!(
            read(json!({"suggestions": [{"text": " "}, {"kind": "x"}, {"text": "Run the tests"}, {"text": "b"}]})),
            AirRecord::Read(Some("Run the tests".into()))
        );
        assert_eq!(read(json!({"suggestions": []})), AirRecord::Read(None));
        assert_eq!(read(json!({"suggestions": [{"text": "\n"}]})), AirRecord::Read(None));
        assert!(malformed(read(json!({"suggestions": "x"}))));
        assert!(malformed(read(json!([]))));
        assert_eq!(prompt_suggestion(&air(json!({}))), AirRecord::Absent);
        // A root key, not in the namespace: its version doesn't matter.
        let mut meta = air_v2(json!({}));
        meta["promptSuggestions"] = json!({"suggestions": [{"text": "a"}]});
        assert_eq!(prompt_suggestion(&meta), AirRecord::Read(Some("a".into())));
        let long = "é".repeat(MAX_SUGGESTION);
        let cut = first_suggestion([long.as_str()]).unwrap_or_default();
        assert!(cut.len() <= MAX_SUGGESTION && cut.len() > MAX_SUGGESTION - 2 && long.starts_with(&cut));
    }

    #[test]
    fn a_tool_hint_is_one_of_three() {
        assert_eq!(
            tool_hint(&air(json!({"commandTitle": "Check Python version"}))),
            AirRecord::Read(ToolHint::Command {
                description: "Check Python version".into()
            })
        );
        assert_eq!(
            tool_hint(&air(json!({"mcp": {"server": "capture", "tool": "echo", "x": 1}}))),
            AirRecord::Read(ToolHint::Mcp {
                server: "capture".into(),
                tool: "echo".into()
            })
        );
        assert_eq!(
            tool_hint(&air(json!({"skill": {"name": "shout", "path": "C:\\s\\SKILL.md"}}))),
            AirRecord::Read(ToolHint::Skill {
                name: "shout".into(),
                path: Some("C:\\s\\SKILL.md".into())
            })
        );
        assert_eq!(
            tool_hint(&air(json!({"skill": {"name": "shout"}}))),
            AirRecord::Read(ToolHint::Skill {
                name: "shout".into(),
                path: None
            })
        );
        assert!(matches!(
            tool_hint(&air(json!({"commandTitle": "t", "mcp": {"server": "s", "tool": "t"}}))),
            AirRecord::Read(ToolHint::Command { .. })
        ));
        assert!(malformed(tool_hint(&air(json!({"commandTitle": 1})))));
        assert!(malformed(tool_hint(&air(json!({"mcp": {"server": "s"}})))));
        assert!(malformed(tool_hint(&air(json!({"skill": {"path": "p"}})))));
        assert!(malformed(tool_hint(&air(json!({"skill": "shout"})))));
        assert_eq!(tool_hint(&air(json!({}))), AirRecord::Absent);
        assert_eq!(why(tool_hint(&air_v2(json!({"commandTitle": "t"})))), NAMESPACE);
    }

    #[test]
    fn a_mode_kind_is_one_of_four() {
        let read = |kind: Value| mode_kind(&air(json!({"kind": kind})));
        assert_eq!(read(json!("standard")), AirRecord::Read(ModeKind::Standard));
        assert_eq!(read(json!("plan")), AirRecord::Read(ModeKind::Plan));
        assert_eq!(read(json!("auto_review")), AirRecord::Read(ModeKind::AutoReview));
        assert_eq!(read(json!("full_access")), AirRecord::Read(ModeKind::FullAccess));
        assert!(malformed(read(json!("yolo"))));
        assert!(malformed(read(json!(1))));
        assert_eq!(mode_kind(&air(json!({}))), AirRecord::Absent);
        assert_eq!(why(mode_kind(&air_v2(json!({"kind": "plan"})))), NAMESPACE);
    }

    #[test]
    fn a_skill_command_has_its_path() {
        assert_eq!(
            command_skill(&air(json!({"kind": "skill", "skillPath": "/s/SKILL.md"}))),
            AirRecord::Read(SkillMark {
                path: "/s/SKILL.md".into()
            })
        );
        assert_eq!(command_skill(&air(json!({"kind": "builtin"}))), AirRecord::Absent);
        assert_eq!(command_skill(&air(json!({}))), AirRecord::Absent);
        assert!(malformed(command_skill(&air(json!({"kind": "skill"})))));
        assert!(malformed(command_skill(&air(json!({"kind": "skill", "skillPath": 1})))));
        assert!(malformed(command_skill(&air(json!({"kind": ["skill"]})))));
        assert_eq!(why(command_skill(&air_v2(json!({"kind": "skill", "skillPath": "p"})))), NAMESPACE);
    }

    #[test]
    fn a_message_phase_is_commentary_or_the_final_answer() {
        let read = |phase: Value| message_phase(&air(json!({"phase": phase})));
        assert_eq!(read(json!("commentary")), AirRecord::Read(MessagePhase::Commentary));
        assert_eq!(read(json!("final_answer")), AirRecord::Read(MessagePhase::FinalAnswer));
        assert!(malformed(read(json!("summary"))));
        assert!(malformed(read(json!(1))));
        assert!(malformed(read(Value::Null)));
        assert_eq!(message_phase(&air(json!({}))), AirRecord::Absent);
        assert_eq!(message_phase(&json!({"codex": {"phase": "commentary"}})), AirRecord::Absent);
        assert_eq!(why(message_phase(&air_v2(json!({"phase": "commentary"})))), NAMESPACE);
    }

    #[test]
    fn a_command_action_sets_an_option_or_prefixes_a_prompt() {
        let read = |action: Value| command_action(&air(json!({"commandAction": action})));
        assert_eq!(
            read(json!({"kind": "setConfigOption", "configId": "collaboration_mode", "value": "plan",
                "resetValue": "default", "presentation": "state", "x": 1})),
            AirRecord::Read(CommandAction::SetOption {
                config: "collaboration_mode".into(),
                value: "plan".into(),
                reset: Some("default".into()),
            })
        );
        assert_eq!(
            read(json!({"kind": "setConfigOption", "configId": "c", "value": "v"})),
            AirRecord::Read(CommandAction::SetOption {
                config: "c".into(),
                value: "v".into(),
                reset: None,
            })
        );
        assert_eq!(
            read(json!({"kind": "prefixPrompt", "presentation": "state"})),
            AirRecord::Read(CommandAction::PrefixPrompt)
        );
        assert!(malformed(read(json!({"kind": "openPanel"}))));
        assert!(malformed(read(json!({"configId": "c", "value": "v"}))));
        assert!(malformed(read(json!({"kind": "setConfigOption", "value": "v"}))));
        assert!(malformed(read(json!({"kind": "setConfigOption", "configId": "c", "value": 1}))));
        assert!(malformed(read(json!({"kind": "setConfigOption", "configId": "c", "value": "v", "resetValue": 2}))));
        assert!(malformed(read(json!("setConfigOption"))));
        assert_eq!(command_action(&air(json!({}))), AirRecord::Absent);
        assert_eq!(why(command_action(&air_v2(json!({"commandAction": {"kind": "prefixPrompt"}})))), NAMESPACE);
    }

    #[test]
    fn a_plan_delta_is_a_string() {
        assert_eq!(
            plan_delta(&air(json!({"contentDelta": "\n2. Fix it."}))),
            AirRecord::Read("\n2. Fix it.".into())
        );
        assert_eq!(plan_delta(&air(json!({"contentDelta": ""}))), AirRecord::Read(String::new()));
        assert!(malformed(plan_delta(&air(json!({"contentDelta": ["x"]})))));
        assert!(malformed(plan_delta(&air(json!({"contentDelta": null})))));
        assert_eq!(plan_delta(&air(json!({}))), AirRecord::Absent);
        assert_eq!(why(plan_delta(&air_v2(json!({"contentDelta": "x"})))), NAMESPACE);
    }

    /// `agents-form-elicitation`, decision 2: both spellings, in Claude's
    /// shape and Codex's.
    #[test]
    fn a_custom_answer_names_its_select_in_either_spelling_and_shape() {
        let read = |question: &str| AirRecord::Read(CustomAnswer { question: question.into() });
        let object = json!({"questionId": "question_0", "isCustomAnswer": true});
        // Claude's object, in the namespace, at the root, and in both.
        assert_eq!(custom_answer(&air(json!({"customAnswer": object}))), read("question_0"));
        assert_eq!(custom_answer(&json!({"_askUserQuestionCustomAnswer": object})), read("question_0"));
        let mut both = air(json!({"customAnswer": object}));
        both["_askUserQuestionCustomAnswer"] = object.clone();
        assert_eq!(custom_answer(&both), read("question_0"));
        // Codex's `true`, its select beside it under `codex`.
        let codex = |mark: Value| {
            let mut meta = air(json!({"customAnswer": mark.clone()}));
            meta["_askUserQuestionCustomAnswer"] = mark;
            meta["codex"] = json!({"questionId": "fruit", "role": "user_note", "isSecret": false});
            meta
        };
        assert_eq!(custom_answer(&codex(json!(true))), read("fruit"));
        let mut root_only = json!({"_askUserQuestionCustomAnswer": true});
        root_only["codex"] = json!({"questionId": "fruit"});
        assert_eq!(custom_answer(&root_only), read("fruit"));
        // A `true` with no `questionId` names nothing.
        assert!(malformed(custom_answer(&json!({"_askUserQuestionCustomAnswer": true}))));
        assert!(malformed(custom_answer(&air(json!({"customAnswer": true})))));
        let mut empty = json!({"_askUserQuestionCustomAnswer": true});
        empty["codex"] = json!({"questionId": ""});
        assert!(malformed(custom_answer(&empty)));
        // Any other value.
        for other in [
            json!(false),
            json!("question_0"),
            json!(1),
            json!(null),
            json!([]),
            json!({"questionId": "question_0"}),
            json!({"questionId": "question_0", "isCustomAnswer": false}),
            json!({"questionId": 3, "isCustomAnswer": true}),
            json!({"questionId": "", "isCustomAnswer": true}),
        ] {
            assert!(malformed(custom_answer(&json!({"_askUserQuestionCustomAnswer": other}))), "{other}");
            assert!(malformed(custom_answer(&air(json!({"customAnswer": other})))), "{other}");
        }
        // An unread namespace falls back to the root spelling.
        assert_eq!(why(custom_answer(&air_v2(json!({"customAnswer": object})))), NAMESPACE);
        let mut fallback = air_v2(json!({"customAnswer": object}));
        fallback["_askUserQuestionCustomAnswer"] = object.clone();
        assert_eq!(custom_answer(&fallback), read("question_0"));
        assert_eq!(custom_answer(&json!({})), AirRecord::Absent);
        assert_eq!(custom_answer(&air(json!({}))), AirRecord::Absent);
    }

    /// The elicitation captures (`agents-form-elicitation`, task 1.1): every
    /// custom field's mark reads, Claude's naming its select by object and
    /// Codex's by `true` and its `questionId`, and nothing else is marked.
    #[test]
    fn the_elicitation_captures_custom_answers_read() {
        let logs: [(&str, &[u8]); 8] = [
            ("single", include_bytes!("../../tests/fixtures/acp/claude-agent-acp-0.117.1-elicitation-single.log")),
            ("multi", include_bytes!("../../tests/fixtures/acp/claude-agent-acp-0.117.1-elicitation-multi.log")),
            ("two", include_bytes!("../../tests/fixtures/acp/claude-agent-acp-0.117.1-elicitation-two.log")),
            ("plan", include_bytes!("../../tests/fixtures/acp/codex-acp-2.14.0-elicitation-codex-plan.log")),
            ("default", include_bytes!("../../tests/fixtures/acp/codex-acp-2.14.0-elicitation-codex-default.log")),
            ("late-cancel", include_bytes!("../../tests/fixtures/acp/codex-acp-2.14.0-elicitation-late-cancel.log")),
            ("late-prompt", include_bytes!("../../tests/fixtures/acp/codex-acp-2.14.0-elicitation-late-prompt.log")),
            ("two-forms", include_bytes!("../../tests/fixtures/acp/codex-acp-2.14.0-elicitation-two-forms.log")),
        ];
        let (mut claude, mut codex) = (0, 0);
        for (name, log) in logs {
            for line in log.split(|b| *b == b'\n') {
                let Some(body) = line.strip_prefix(b"a>c\t") else { continue };
                let Ok(message) = serde_json::from_slice::<Value>(body) else { continue };
                if message["method"] != "elicitation/create" {
                    continue;
                }
                let Some(properties) = message["params"]["requestedSchema"]["properties"].as_object() else {
                    panic!("{name}: no properties");
                };
                for (key, property) in properties {
                    let mark = custom_answer(property.get("_meta").unwrap_or(&Value::Null));
                    let custom = key.ends_with("_custom") || key.ends_with("_note");
                    match mark {
                        AirRecord::Read(CustomAnswer { question }) => {
                            assert!(custom, "{name}: {key}");
                            assert!(properties.contains_key(&question), "{name}: {key} names {question}");
                            assert!(key.starts_with(&question), "{name}: {key} names {question}");
                            if key.ends_with("_custom") {
                                claude += 1;
                            } else {
                                codex += 1;
                            }
                        }
                        AirRecord::Absent => assert!(!custom, "{name}: {key}"),
                        AirRecord::Unread { why } => panic!("{name}: {key}: {why:?}"),
                    }
                }
            }
        }
        assert!(claude >= 4, "{claude} of Claude's marks");
        assert!(codex >= 5, "{codex} of Codex's marks");
    }

    /// Codex's AIR captures (`agents-air-codex`): every agent chunk has a
    /// phase, `/plan` sets `collaboration_mode` and `/goal` prefixes, and a
    /// streamed plan's later updates carry their appended text.
    #[test]
    fn codexs_captures_records_read() {
        let logs: [&[u8]; 4] = [
            include_bytes!("../../tests/fixtures/acp/codex-acp-2.13.0-air-bash.log"),
            include_bytes!("../../tests/fixtures/acp/codex-acp-2.13.0-air-options.log"),
            include_bytes!("../../tests/fixtures/acp/codex-acp-2.13.0-air-plan-stream.log"),
            include_bytes!("../../tests/fixtures/acp/codex-acp-2.13.0-air-load-phases-load.log"),
        ];
        let mut metas = Vec::new();
        for log in logs {
            for line in log.split(|b| *b == b'\n') {
                let Some(body) = line.strip_prefix(b"a>c\t") else { continue };
                let Ok(message) = serde_json::from_slice::<Value>(body) else { continue };
                collect_metas(&message, &mut metas);
            }
        }
        let count = |read: &dyn Fn(&Value) -> bool| metas.iter().filter(|meta| read(meta)).count();
        assert!(count(&|meta| message_phase(meta).read() == Some(MessagePhase::Commentary)) > 0);
        assert!(count(&|meta| message_phase(meta).read() == Some(MessagePhase::FinalAnswer)) > 0);
        assert!(count(&|meta| command_action(meta).read() == Some(CommandAction::PrefixPrompt)) > 0);
        assert!(
            count(&|meta| matches!(
                command_action(meta),
                AirRecord::Read(CommandAction::SetOption { ref config, .. }) if config == "collaboration_mode"
            )) > 0
        );
        assert_eq!(count(&|meta| plan_delta(meta).read().is_some()), 6);
        let unread = |record: AirRecord<()>| matches!(record, AirRecord::Unread { .. });
        for meta in &metas {
            assert!(!unread(why(message_phase(meta))), "{meta}");
            assert!(!unread(why(command_action(meta))), "{meta}");
            assert!(!unread(why(plan_delta(meta))), "{meta}");
        }
    }

    /// The `_meta` values the AIR captures carried, each through every
    /// reader: the records the design notes as captured read.
    #[test]
    fn the_captures_records_read() {
        let captures: [&[u8]; 4] = [
            include_bytes!("../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-edit-write.log"),
            include_bytes!("../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-plan.log"),
            include_bytes!("../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-mcp-skill.log"),
            include_bytes!("../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-compact.log"),
        ];
        let bash: &[u8] = include_bytes!("../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-bash.log");
        let options: &[u8] = include_bytes!("../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-options.log");
        let mut metas = Vec::new();
        for log in captures.iter().chain([&bash, &options]) {
            for line in log.split(|b| *b == b'\n') {
                let Some(body) = line.strip_prefix(b"a>c\t") else { continue };
                let Ok(message) = serde_json::from_slice::<Value>(body) else { continue };
                collect_metas(&message, &mut metas);
            }
        }
        let count = |read: &dyn Fn(&Value) -> bool| metas.iter().filter(|meta| read(meta)).count();
        assert!(count(&|meta| diff_patch(meta).read().is_some_and(|text| text.starts_with("diff --git"))) > 0);
        assert!(count(&|meta| permission(meta).read().is_some_and(|p| p.title == "Ready to code?")) > 0);
        assert!(count(&|meta| matches!(tool_hint(meta), AirRecord::Read(ToolHint::Command { .. }))) > 0);
        assert!(count(&|meta| matches!(tool_hint(meta), AirRecord::Read(ToolHint::Mcp { .. }))) > 0);
        assert!(count(&|meta| matches!(tool_hint(meta), AirRecord::Read(ToolHint::Skill { .. }))) > 0);
        assert!(count(&|meta| context_compaction(meta).read().is_some_and(|f| f.before == Some(46657))) > 0);
        assert!(count(&|meta| recommended_value(meta).read().is_some()) > 0);
        assert!(count(&|meta| reasoning_efforts(meta).read().is_some()) > 0);
        assert!(count(&|meta| mode_kind(meta).read() == Some(ModeKind::Standard)) > 0);
        // Nothing the captures carried is unreadable.
        let unread = |record: AirRecord<()>| matches!(record, AirRecord::Unread { .. });
        for meta in &metas {
            assert!(!unread(why(diff_patch(meta))), "{meta}");
            assert!(!unread(why(permission(meta))), "{meta}");
            assert!(!unread(why(tool_hint(meta))), "{meta}");
            assert!(!unread(why(context_compaction(meta))), "{meta}");
            assert!(!unread(why(reasoning_efforts(meta))), "{meta}");
            assert!(!unread(why(recommended_value(meta))), "{meta}");
        }
    }

    /// Every `_meta` object anywhere in `value`.
    fn collect_metas(value: &Value, metas: &mut Vec<Value>) {
        match value {
            Value::Object(object) => {
                for (key, inner) in object {
                    if key == "_meta" {
                        metas.push(inner.clone());
                    }
                    collect_metas(inner, metas);
                }
            }
            Value::Array(items) => items.iter().for_each(|item| collect_metas(item, metas)),
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
        }
    }

    /// A fixed-seed xorshift, so the property run is the same every time.
    struct XorShift(u64);

    impl XorShift {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n.max(1) as u64) as usize
        }
    }

    const KEYS: [&str; 58] = [
        "customAnswer", "_askUserQuestionCustomAnswer", "questionId", "isCustomAnswer", "codex",
        "jetbrains", "air", "version", "diffPatch", "format", "text", "permission", "title",
        "description", "recommendedValue", "reasoningEfforts", "values", "recommended",
        "sessionFailure", "id", "revision", "category", "severity", "actions", "contextCompaction",
        "trigger", "preTokens", "durationMs", "loadReplayEnd", "promptSuggestions", "suggestions",
        "commandTitle", "mcp", "kind", "skillPath", "phase", "commandAction", "configId", "value",
        "resetValue", "contentDelta", "subagent", "asyncTasks", "backgrounded", "goal", "objective",
        "status", "tokensUsed", "tokenBudget", "timeUsedSeconds", "updatedAt", "controlMethod",
        "claudeCode", "parentToolUseId", "toolName", "to", "recipient", "message",
    ];

    /// Arbitrary JSON, its keys mostly the readers' own.
    fn arbitrary(rng: &mut XorShift, depth: usize) -> Value {
        match rng.below(if depth == 0 { 6 } else { 9 }) {
            0 => Value::Null,
            1 => json!(rng.below(3) == 0),
            2 => json!(rng.below(4) as i64 - 1),
            3 => json!(rng.below(1000) as f64 / 7.0 - 3.0),
            4 => json!(
                ["git_patch", "skill", "", "error", "limit", "retry", "é", "commentary", "setConfigOption", "prefixPrompt"]
                    [rng.below(10)]
            ),
            5 => json!(1),
            6 | 7 => {
                let mut object = Map::new();
                for _ in 0..rng.below(5) {
                    object.insert(KEYS[rng.below(KEYS.len())].into(), arbitrary(rng, depth - 1));
                }
                Value::Object(object)
            }
            _ => Value::Array((0..rng.below(4)).map(|_| arbitrary(rng, depth - 1)).collect()),
        }
    }

    #[test]
    fn no_reader_panics_on_arbitrary_json() {
        let mut rng = XorShift(0x2545_f491_4f6c_dd1d);
        for _ in 0..20_000 {
            let mut meta = arbitrary(&mut rng, 4);
            if rng.below(2) == 0 {
                if rng.below(2) == 0
                    && let Value::Object(namespace) = &mut meta
                {
                    namespace.insert("version".into(), json!(1));
                }
                meta = json!({"jetbrains": {"air": meta}});
            }
            let _ = diff_patch(&meta);
            let _ = permission(&meta);
            let _ = recommended_value(&meta);
            let _ = reasoning_efforts(&meta);
            let _ = session_failure(&meta);
            let _ = context_compaction(&meta);
            let _ = load_replay_end(&meta);
            let _ = prompt_suggestion(&meta);
            let _ = tool_hint(&meta);
            let _ = mode_kind(&meta);
            let _ = command_skill(&meta);
            let _ = message_phase(&meta);
            let _ = command_action(&meta);
            let _ = plan_delta(&meta);
            let _ = custom_answer(&meta);
            // `agents-air-background-work`, task 2.1.
            let _ = backgrounded(&meta);
            let _ = parent_tool_use(&meta);
            let _ = plan_file(&meta);
            let _ = sends_message(&meta);
            if let Said::Is(form) = message(&meta) {
                assert!(form.text.len() <= MAX_CHILD_TASK + 4);
            }
            if let Some(control) = goal_control(&meta) {
                assert!(control.actions().len() <= GoalAction::ALL.len());
            }
            if let AirRecord::Read(Some(snapshot)) = goal_snapshot(&meta) {
                assert!(!snapshot.goal.objective.is_empty() && snapshot.goal.actions.is_empty());
            }
        }
    }

    // --- background work (agents-air-background-work) ---------------------

    /// Task 2.1, decision 6: `subagent: true` is the subagent hint, after
    /// the three others; `false` is none; another shape or version is
    /// unread.
    #[test]
    fn the_subagent_hint_reads_after_the_others() {
        assert_eq!(tool_hint(&air(json!({"subagent": true}))), AirRecord::Read(ToolHint::Subagent));
        assert_eq!(tool_hint(&air(json!({"subagent": false}))), AirRecord::Absent);
        assert!(malformed(tool_hint(&air(json!({"subagent": "yes"})))));
        assert_eq!(why(tool_hint(&air_v2(json!({"subagent": true})))), NAMESPACE);
        assert_eq!(
            tool_hint(&air(json!({"subagent": true, "skill": {"name": "s"}}))),
            AirRecord::Read(ToolHint::Skill { name: "s".into(), path: None })
        );
        assert_eq!(tool_hint(&json!({})), AirRecord::Absent);
    }

    /// Task 2.1, decision 7: `asyncTasks.backgrounded`, as Codex and Claude
    /// send it.
    #[test]
    fn the_backgrounded_marker_reads() {
        assert_eq!(backgrounded(&air(json!({"asyncTasks": {"backgrounded": true}}))), AirRecord::Read(true));
        assert_eq!(backgrounded(&air(json!({"asyncTasks": {"backgrounded": false}}))), AirRecord::Read(false));
        assert_eq!(backgrounded(&air(json!({"asyncTasks": {}}))), AirRecord::Read(false));
        assert_eq!(backgrounded(&air(json!({}))), AirRecord::Absent);
        assert_eq!(backgrounded(&json!({})), AirRecord::Absent);
        assert!(malformed(backgrounded(&air(json!({"asyncTasks": {"backgrounded": 1}})))));
        assert!(malformed(backgrounded(&air(json!({"asyncTasks": true})))));
        assert_eq!(why(backgrounded(&air_v2(json!({"asyncTasks": {"backgrounded": true}})))), NAMESPACE);
        // As both agents send it: a namespace with no version.
        let sent = json!({"jetbrains": {"air": {"asyncTasks": {"backgrounded": true}}}});
        assert_eq!(backgrounded(&sent), AirRecord::Read(true));
        assert_eq!(backgrounded(&json!({"jetbrains": {"air": {}}})), AirRecord::Absent);
        assert!(malformed(backgrounded(&json!({"jetbrains": {"air": {"asyncTasks": 1}}}))));
        // Other readers still want version 1.
        assert_eq!(why(tool_hint(&json!({"jetbrains": {"air": {"subagent": true}}}))), NAMESPACE);
    }

    /// Task 2.1, decision 12: Claude's and Codex's snapshots as captured,
    /// `null` clearing, and an unknown status or no objective unread.
    #[test]
    fn a_goal_snapshot_reads_claudes_and_codexs_shapes() {
        let claude = json!({"goal": {"objective": "ship it", "status": "active", "controlMethod": "_session/goal"}});
        assert_eq!(
            goal_snapshot(&air(claude)),
            AirRecord::Read(Some(GoalSnapshot {
                goal: Goal {
                    objective: "ship it".into(),
                    status: GoalStatus::Active,
                    tokens: None,
                    budget: None,
                    seconds: None,
                    actions: Vec::new(),
                },
                updated: None,
            }))
        );
        let codex = json!({"goal": {"objective": "o", "status": "paused", "tokenBudget": null, "tokensUsed": 1200,
            "timeUsedSeconds": 31, "createdAt": 1_765_000_000_000_u64, "updatedAt": 1_765_000_031_000_u64}});
        assert_eq!(
            goal_snapshot(&air(codex)),
            AirRecord::Read(Some(GoalSnapshot {
                goal: Goal {
                    objective: "o".into(),
                    status: GoalStatus::Paused,
                    tokens: Some(1200),
                    budget: None,
                    seconds: Some(31),
                    actions: Vec::new(),
                },
                updated: Some(1_765_000_031_000),
            }))
        );
        for (status, wanted) in [
            ("blocked", GoalStatus::Blocked),
            ("limited", GoalStatus::Limited),
            ("complete", GoalStatus::Complete),
        ] {
            let read = goal_snapshot(&air(json!({"goal": {"objective": "o", "status": status, "tokenBudget": 9}})));
            let AirRecord::Read(Some(snapshot)) = read else {
                panic!("{status}");
            };
            assert_eq!((snapshot.goal.status, snapshot.goal.budget), (wanted, Some(9)));
        }
        assert_eq!(goal_snapshot(&air(json!({"goal": null}))), AirRecord::Read(None));
        assert_eq!(goal_snapshot(&air(json!({}))), AirRecord::Absent);
        for bad in [
            json!({"objective": "o", "status": "dreaming"}),
            json!({"objective": "", "status": "active"}),
            json!({"status": "active"}),
            json!({"objective": "o"}),
            json!({"objective": "o", "status": "active", "tokensUsed": -1}),
            json!({"objective": "o", "status": "active", "updatedAt": "now"}),
            json!("o"),
        ] {
            assert!(malformed(goal_snapshot(&air(json!({"goal": bad.clone()})))), "{bad}");
        }
        assert_eq!(why(goal_snapshot(&air_v2(json!({"goal": null})))), NAMESPACE);
    }

    /// Task 2.1, decision 12: the goal's control as Claude and Codex
    /// advertise it, beside `capabilities`; another method or version, or
    /// a list that isn't one of strings, is none.
    #[test]
    fn the_goal_control_reads_beside_the_capabilities() {
        let control = |goal: Value| agent_capabilities(&air(json!({"capabilities": ["sessionRewind"], "goal": goal}))).goal;
        assert_eq!(
            control(json!({"version": 1, "controlMethod": "_session/goal", "actions": ["set", "clear"]})),
            Some(GoalControl { pause: false, resume: false, clear: true })
        );
        let codex = control(json!({"version": 1, "controlMethod": "_session/goal",
            "actions": ["set", "pause", "resume", "clear", "explode"]}));
        assert_eq!(codex, Some(GoalControl { pause: true, resume: true, clear: true }));
        assert_eq!(codex.map(GoalControl::actions), Some(GoalAction::ALL.to_vec()));
        assert_eq!(control(json!({"version": 1, "controlMethod": "_session/goal", "actions": []})), Some(GoalControl::default()));
        for none in [
            json!({"version": 2, "controlMethod": "_session/goal", "actions": ["clear"]}),
            json!({"controlMethod": "_session/goal", "actions": ["clear"]}),
            json!({"version": 1, "controlMethod": "_goal", "actions": ["clear"]}),
            json!({"version": 1, "controlMethod": "_session/goal", "actions": ["clear", 1]}),
            json!({"version": 1, "controlMethod": "_session/goal", "actions": "clear"}),
            json!({"version": 1, "controlMethod": "_session/goal"}),
            json!(null),
        ] {
            assert_eq!(control(none.clone()), None, "{none}");
        }
        // The control stands without the capability list, and the list
        // without the control.
        let goal = json!({"version": 1, "controlMethod": "_session/goal", "actions": ["clear"]});
        assert_eq!(
            agent_capabilities(&air(json!({"goal": goal}))),
            AgentAir { goal: Some(GoalControl { pause: false, resume: false, clear: true }), ..AgentAir::default() }
        );
        assert_eq!(agent_capabilities(&air(json!({"capabilities": ["sessionRewind"]}))).goal, None);
        assert_eq!(agent_capabilities(&air_v2(json!({"goal": goal}))).goal, None);
    }

    /// Task 2.1, decisions 4 and 11: Claude's parent tool use and
    /// ExitPlanMode's plan file, kept only whole.
    #[test]
    fn the_parent_tool_use_and_the_plan_file_read_whole() {
        assert_eq!(
            parent_tool_use(&json!({"claudeCode": {"parentToolUseId": "toolu_01", "toolName": "Bash"}})),
            Some("toolu_01".into())
        );
        assert_eq!(
            parent_tool_use(&json!({"claudeCode": {"parentToolUseId": "forked-command-tally"}})),
            Some("forked-command-tally".into())
        );
        for none in [
            json!({"claudeCode": {"parentToolUseId": ""}}),
            json!({"claudeCode": {"parentToolUseId": "a\nb"}}),
            json!({"claudeCode": {"parentToolUseId": "x".repeat(CALL_LIMIT + 1)}}),
            json!({"claudeCode": {"parentToolUseId": 7}}),
            json!({"claudeCode": {}}),
            json!({"parentToolUseId": "toolu_01"}),
            json!(null),
        ] {
            assert_eq!(parent_tool_use(&none), None);
        }
        let path = "C:\\Users\\USER\\.claude\\plans\\plan-how-to-add-kind-snowflake.md";
        assert_eq!(plan_file(&json!({"plan": "# P", "planFilePath": path})), Some(path.into()));
        for none in [
            json!({"planFilePath": ""}),
            json!({"planFilePath": "x".repeat(MAX_PATH + 1)}),
            json!({"planFilePath": 1}),
            json!({"plan": "# P"}),
            json!("planFilePath"),
        ] {
            assert_eq!(plan_file(&none), None);
        }
    }

    /// `agents-subagent-spawn-line` decision 6a, over the capture's lines 25
    /// and 26: the tool is told by its structured name alone, and its input
    /// says whom the message is to and what it says.
    #[test]
    fn a_message_to_a_subagent_reads_by_the_tools_name_and_its_input() {
        assert!(sends_message(&json!({"claudeCode": {"toolName": "SendMessage"}})));
        for other in [
            json!({"claudeCode": {"toolName": "Bash"}}),
            json!({"claudeCode": {"toolName": "sendmessage"}}),
            json!({"claudeCode": {"toolName": ["SendMessage"]}}),
            json!({"claudeCode": {}}),
            json!({"toolName": "SendMessage"}),
            json!(null),
        ] {
            assert!(!sends_message(&other), "{other}");
        }
        let is = |to: &str, text: &str| Said::Is(MessageForm { to: Recipient::Name(to.into()), text: text.into() });
        let captured = json!({"to": "lister", "message": "Please count the files", "summary": "Ask lister to count the files",
            "type": "message", "recipient": "lister", "recipient_kind": "name", "content": "Please count…"});
        assert_eq!(message(&captured), is("lister", "Please count the files"));
        assert_eq!(message(&json!({"recipient": "lister", "message": ""})), is("lister", ""));
        assert_eq!(message(&json!({"to": "lister", "message": "Go"})), is("lister", "Go"));
        assert_eq!(message(&json!({"to": "lister", "recipient_kind": null, "message": "Go"})), is("lister", "Go"));
        // By the subagent's id (`agents-messaged-line-from-call`).
        let by_id = json!({"to": "a2", "recipient": "a2", "recipient_kind": "agent", "message": "Go", "type": "message"});
        assert_eq!(message(&by_id), Said::Is(MessageForm { to: Recipient::Session("a2".into()), text: "Go".into() }));
        // Not come yet.
        assert_eq!(message(&json!({})), Said::Nothing);
        assert_eq!(message(&json!(null)), Said::Nothing);
        for odd in [
            json!({"to": "lister", "recipient": "other", "message": "Go"}),
            json!({"to": "lister", "recipient": null, "message": "Go"}),
            // Not a subagent, as far as Brindle knows.
            json!({"to": "lister", "recipient_kind": "session", "message": "Go"}),
            json!({"to": "lister", "recipient_kind": ["name"], "message": "Go"}),
            json!({"to": "x".repeat(MAX_SESSION_ID + 1), "recipient_kind": "agent", "message": "Go"}),
            json!({"to": "", "message": "Go"}),
            json!({"to": 7, "message": "Go"}),
            json!({"to": "a\nb", "message": "Go"}),
            json!({"to": "x".repeat(MAX_CHILD_NAME + 1), "message": "Go"}),
            json!({"to": "lister"}),
            json!({"to": "lister", "message": ["Go"]}),
            json!({"message": "Go"}),
            json!({"command": "ls"}),
            json!("lister"),
        ] {
            assert_eq!(message(&odd), Said::Unreadable, "{odd}");
        }
        let long = message(&json!({"to": "lister", "message": "é".repeat(MAX_CHILD_TASK)}));
        assert!(matches!(long, Said::Is(form) if form.text.len() == MAX_CHILD_TASK + 4));
    }

    // --- session management (agents-air-session-management) -------------

    /// Decision 2: the four names, at namespace version 1; archive and
    /// rename only with the index; anything else all false.
    #[test]
    fn the_agents_declaration_reads_its_four_names() {
        let declared = |names: Value| agent_capabilities(&air(json!({"capabilities": names})));
        assert_eq!(
            declared(json!(["sessionIndex", "sessionArchive", "sessionRename", "sessionRewind", "diffPatch"])),
            AgentAir { index: true, archive: true, rename: true, rewind: true, goal: None }
        );
        assert_eq!(
            declared(json!(["sessionArchive", "sessionRename", "sessionRewind"])),
            AgentAir { index: false, archive: false, rename: false, rewind: true, goal: None }
        );
        assert_eq!(
            declared(json!(["sessionIndex", "sessionRename"])),
            AgentAir { index: true, archive: false, rename: true, rewind: false, goal: None }
        );
        for unread in [
            json!(["sessionIndex", 7]),
            json!("sessionIndex"),
            json!({"sessionIndex": true}),
            json!(null),
            json!([]),
        ] {
            assert_eq!(declared(unread.clone()), AgentAir::default(), "{unread}");
        }
        assert_eq!(agent_capabilities(&air_v2(json!({"capabilities": ["sessionIndex"]}))), AgentAir::default());
        assert_eq!(agent_capabilities(&json!({"jetbrains": {"air": "x"}})), AgentAir::default());
        assert_eq!(agent_capabilities(&json!({"capabilities": ["sessionIndex"]})), AgentAir::default());
    }

    /// Decision 8: a row's `archived`, `state` and `lastPromptAt`; an
    /// unknown state left out; a field of another type unread.
    #[test]
    fn a_list_rows_record_reads_its_three_fields() {
        assert_eq!(
            list_row(&air(json!({"archived": true, "state": "requires_action",
                "lastPromptAt": "2026-12-11T23:58:32.697Z", "model": "m", "cost": {"amount": 1}}))),
            AirRecord::Read(ListRow {
                archived: true,
                state: Some(RowState::NeedsInput),
                prompted: Some("2026-12-11T23:58:32.697Z".into()),
            })
        );
        for (name, state) in [
            ("running", RowState::Running),
            ("idle", RowState::Idle),
            ("requires_action", RowState::NeedsInput),
            ("reviewing", RowState::Reviewing),
            ("error", RowState::Failed),
        ] {
            assert_eq!(list_row(&air(json!({"state": name}))).read().and_then(|row| row.state), Some(state));
        }
        assert_eq!(list_row(&air(json!({"state": "paused"}))), AirRecord::Read(ListRow::default()));
        assert_eq!(list_row(&air(json!({}))), AirRecord::Read(ListRow::default()));
        assert_eq!(list_row(&air(json!({"archived": null, "state": null}))), AirRecord::Read(ListRow::default()));
        for bad in [json!({"archived": "yes"}), json!({"state": 1}), json!({"lastPromptAt": 5})] {
            assert!(malformed(list_row(&air(bad.clone()))), "{bad}");
        }
        assert_eq!(why(list_row(&air_v2(json!({"archived": true})))), NAMESPACE);
        assert_eq!(list_row(&json!({"other": 1})), AirRecord::Absent);
        assert!(malformed(list_row(&json!({"jetbrains": {"air": []}}))));
    }

    /// Decision 4: each reason the adapters give, an unknown one kept (cut
    /// at `FIELD_LIMIT`, at a character), and anything else refused as
    /// unreadable, never a rewind.
    #[test]
    fn a_rewind_answer_is_rewound_or_refused() {
        assert_eq!(rewind_answer(&json!({"rewound": true})), RewindAnswer::Rewound);
        assert_eq!(rewind_answer(&json!({"rewound": true, "reason": "busy"})), RewindAnswer::Rewound);
        for (reason, refusal) in [
            ("busy", RewindRefusal::Busy),
            ("backgroundWork", RewindRefusal::BackgroundWork),
            ("beforeCompaction", RewindRefusal::BeforeCompaction),
            ("providerRefused", RewindRefusal::ProviderRefused),
            ("persistFailed", RewindRefusal::PersistFailed),
            ("quotaExceeded", RewindRefusal::Other { reason: "quotaExceeded".into() }),
        ] {
            assert_eq!(rewind_answer(&json!({"rewound": false, "reason": reason})), RewindAnswer::Refused(refusal));
        }
        let long = "é".repeat(FIELD_LIMIT);
        let RewindAnswer::Refused(RewindRefusal::Other { reason }) =
            rewind_answer(&json!({"rewound": false, "reason": long}))
        else {
            panic!("a long reason");
        };
        assert!(reason.len() <= FIELD_LIMIT && reason.len() > FIELD_LIMIT - 2 && reason.chars().all(|c| c == 'é'));
        let unread = RewindAnswer::Refused(RewindRefusal::Other { reason: UNREAD_REWIND.into() });
        for answer in [
            json!({"rewound": false}),
            json!({"rewound": false, "reason": ""}),
            json!({"rewound": false, "reason": 7}),
            json!({"rewound": "true"}),
            json!({"rewound": 1}),
            json!({}),
            json!(null),
            json!([true]),
            json!(true),
        ] {
            assert_eq!(rewind_answer(&answer), unread, "{answer}");
        }
    }

    /// A property test: over arbitrary JSON, the three readers never
    /// panic; archive and rename are never declared without the index; a
    /// rewind is read only from a `rewound` of `true`; and a kept reason
    /// is never past its bound.
    #[test]
    fn the_session_management_readers_take_any_json() {
        let names = ["sessionIndex", "sessionArchive", "sessionRename", "sessionRewind", "x"];
        let states = ["running", "idle", "requires_action", "reviewing", "error", "paused"];
        let reasons = ["busy", "backgroundWork", "beforeCompaction", "providerRefused", "persistFailed", "", "later"];
        let mut rng = XorShift(0x5be0_cd19_137e_2179);
        let (mut indexed, mut rows, mut rewound, mut refused) = (0, 0, 0, 0);
        for _ in 0..20_000 {
            let mut namespace = match arbitrary(&mut rng, 3) {
                Value::Object(object) => object,
                other => Map::from_iter([("x".to_owned(), other)]),
            };
            if rng.below(4) != 0 {
                namespace.insert("version".into(), json!(1));
            }
            let list: Vec<Value> = (0..rng.below(6))
                .map(|_| if rng.below(8) == 0 { arbitrary(&mut rng, 1) } else { json!(names[rng.below(names.len())]) })
                .collect();
            namespace.insert("capabilities".into(), Value::Array(list));
            for (key, value) in [
                ("archived", if rng.below(4) == 0 { arbitrary(&mut rng, 1) } else { json!(rng.below(2) == 0) }),
                ("state", if rng.below(4) == 0 { arbitrary(&mut rng, 1) } else { json!(states[rng.below(states.len())]) }),
                ("lastPromptAt", if rng.below(4) == 0 { arbitrary(&mut rng, 1) } else { json!("2026-12-11T00:00:00Z") }),
            ] {
                if rng.below(3) != 0 {
                    namespace.insert(key.into(), value);
                }
            }
            let meta = json!({"jetbrains": {"air": Value::Object(namespace)}});
            let declared = agent_capabilities(&meta);
            assert!(declared.index || !(declared.archive || declared.rename), "{meta}");
            indexed += usize::from(declared.index);
            if let AirRecord::Read(_) = list_row(&meta) {
                rows += 1;
            }
            let mut answer = arbitrary(&mut rng, 2);
            if rng.below(2) == 0 {
                answer = json!({"rewound": rng.below(3) == 0, "reason": reasons[rng.below(reasons.len())]});
            }
            match rewind_answer(&answer) {
                RewindAnswer::Rewound => {
                    assert_eq!(answer.get("rewound"), Some(&json!(true)), "{answer}");
                    rewound += 1;
                }
                RewindAnswer::Refused(refusal) => {
                    if let RewindRefusal::Other { reason } = refusal {
                        assert!(!reason.is_empty() && reason.len() <= FIELD_LIMIT);
                    }
                    refused += 1;
                }
            }
        }
        assert!(indexed > 1000 && rows > 1000 && rewound > 1000 && refused > 1000, "{indexed} {rows} {rewound} {refused}");
    }
}
