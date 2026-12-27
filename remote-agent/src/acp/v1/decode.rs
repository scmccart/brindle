//! What an ACP v1 agent writes, read into the forms (`acp::forms`): the
//! params or result of each method the reducer reads, decoded into
//! Brindle's own closed types through the schema crate's types where the
//! spike found them lenient enough (design decision 5 of `agents-sessions`).
//! With [`super::encode`], the only code naming `agent_client_protocol_schema::v1`,
//! a v1 method name or a v1 field name (`ports R14`).
//!
//! Each failure is confined to one message: an unknown method, an unknown
//! update kind or a malformed message is one skipped item ([`BadParams`]).
//!
//! - **`session/update`** is dispatched here on its `sessionUpdate` kind,
//!   never through the crate's `SessionUpdate` enum, which costs the helper
//!   more than a megabyte (decision 5, check 2). Only chunks, tool calls,
//!   tool call updates, `session_info_update` and (OpenSpec change
//!   `agents-commands`) `available_commands_update`, `config_option_update`
//!   and `current_mode_update`, and (`agents-session-info`)
//!   `usage_update`, and (`agents-plans`) `plan`, `plan_update` and
//!   `plan_removed`, and (`agents-air-extensions`) `compaction_update`,
//!   `compaction_summary_chunk` and `prompt_suggestions_update`, and
//!   (`agents-air-session-management`) `cursor_update`, and
//!   (`agents-remote-control`) `notice`, are decoded; every
//!   other kind is [`Update::Ignored`]. `cursor_update` and each chunk's
//!   `messageId` are read by hand ([`cursor`], [`message_id`]), since the
//!   crate's types for them are behind features that stay off; an
//!   unreadable cursor is ignored, and an unreadable id is none.
//!   `session_info_update` and `usage_update` keep every key they carry,
//!   the typed ones read and the rest as sent (`agents-session-info`
//!   decision 14), but for the AIR keys the reducer reads, which are taken
//!   out (`agents-air-extensions` decision 12).
//! - **AIR** (`agents-air-extensions`): each message's `_meta` records are
//!   read through [`crate::acp::air`] into the forms, an absent record
//!   leaving the message as before: a `diff` item's Git patch
//!   ([`ToolItemForm::Patched`], or [`ToolItemForm::Unavailable`] when
//!   unread), a permission's presentation, a tool call's hint, an option's
//!   recommendation and a choice's efforts and mode kind, a command's
//!   skill and (`agents-air-codex`) the option it sets, an agent chunk's
//!   phase, a Markdown plan update's appended text ([`PlanChange::Append`],
//!   or unreadable), a session info update's failure, replay end and predicted
//!   prompt, a compaction's facts, the prompt answer's failure
//!   ([`Answered`]), and (`agents-air-session-management`) `initialize`'s
//!   declaration in the answer's own `_meta` and a listed conversation's
//!   record. `sessionCapabilities.fork` is read by hand, as `title` is. `prompt_suggestions_update` is read by hand
//!   ([`standard_suggestion`]), since the crate's type is behind a feature
//!   that stays off; a shape it doesn't expect is ignored.
//! - **Session options** are read by hand from the raw JSON, item by item
//!   ([`start_options`]): config options, then one option made from v1's
//!   `modes` and one from the unstable `models` list when no config option
//!   has their category, keyed [`OptionKey::Modes`] and
//!   [`OptionKey::Models`].
//! - **The stop reason** is read from the result's `Value`, since the crate's
//!   `StopReason` has no catch-all: a reason Brindle doesn't know is
//!   [`StopReason::Other`]. A compaction's status Brindle doesn't know is
//!   kept by its name too.
//! - **A permission request** is decoded by hand, keeping an option kind
//!   Brindle doesn't know as text ([`OptionKind::Unknown`]), and its id is in
//!   the envelope, so even a request whose params fail to decode can be
//!   answered.
//! - **Login methods** (`initialize`'s `authMethods`) are read by hand, one
//!   at a time ([`auth_methods`], OpenSpec change `agents-login`), and left
//!   out of what the schema crate decodes, so a bad method is one left out,
//!   never a lost `initialize`.
//! - **An auth status** (`auth/status_update` and `_auth/status_update`,
//!   OpenSpec change `agents-billing-plan`) is read by hand, keeping the
//!   login's kind, plan and label and nothing of the account behind it
//!   ([`auth_status`]).
//!
//! The crate's enums are `#[non_exhaustive]`, so they are mapped onto
//! `brindle_transcript`'s closed ones here, and the reducer never matches
//! one of them.

use std::collections::BTreeMap;

use agent_client_protocol_schema::MaybeUndefined;
use agent_client_protocol_schema::v1 as acp;
use brindle_remote_protocol::serde_json::{self, Map, Value};
use brindle_transcript::{
    CompactionStatus, ContextUsage, Exit, Location, LoginKind, LoginMethod, OptionCategory, OptionChoice, OptionControl,
    MAX_PATH, PermissionKind, RAW_LIMIT, SessionOption, SlashCommand, StopReason, ToolKind, ToolStatus, clean,
};

use crate::acp::air::{self, AgentAir, AirRecord, CommandAction};
use brindle_transcript::SetsOption;
use crate::acp::envelope::{BadParams, Id, RpcError};
use crate::acp::limits::{FIELD_LIMIT, MAX_CITATION_TEXT, MAX_CITATION_URI, MAX_CURSOR_ID};
use crate::acp::limits::{MAX_QUOTA, MAX_QUOTA_METERS, MAX_QUOTA_POOLS, MAX_QUOTA_TEXT};
use crate::acp::forms::QuotaRead;
use crate::usage::bounded;
use brindle_transcript::{AccountKind, Login};
use brindle_transcript::{
    Amounts, MeterStatus, Nano, PoolState, QuotaMeter, QuotaPool, QuotaSnapshot, QuotaSource, Share, Unit, WindowLength,
    parse_rfc3339,
};
use crate::acp::forms::{Anchor, AnchorKind, Cursor, CursorUses, Position};
use crate::acp::patch::MAX_PATCH;
use crate::acp::forms::{
    Answered, CompactionForm, SuggestionForm,
    AgentInfo, Content, ContentKind, Continued, CostForm, InfoUpdate, Initialized, Listed,
    Listing, ListedRow, MAX_LOGIN_ARG, UsageUpdate,
    MAX_LOGIN_ARGS,
    MAX_LOGIN_DESCRIPTION, MAX_LOGIN_ID, MAX_LOGIN_METHODS, MAX_LOGIN_METHODS_LEN, Methods,
    NewSession, NotificationKind, Offered, OfferedOption, OptionKey, OptionKind, OutputForm, OwnTool, Patch, PermissionRequest, PromptSupport, RequestKind,
    RequestedOption, SessionUpdate, ToolCall, ToolChange, ToolDetail, ToolItemForm,
    Failure, ToldOfCalls, Update, CreateTerminal, TerminalMethod, TerminalRequest,
};
use brindle_transcript::Continuation;
use brindle_transcript::{ItemStatus, Plan, PlanBody, PlanItem, Priority};
use brindle_transcript::{Choice, FieldKind, TextFormat};
use crate::acp::forms::PlanChange;
use crate::acp::forms::{BackgroundKind, ProgressForm, Said, SpawnForm, Steered, StopAnswer, TaskForm};
use brindle_transcript::{ChildEnd, TaskKind, TaskState};
use brindle_transcript::NoticeLevel;
use crate::acp::forms::AgentNotice;
use crate::acp::forms::{AnswerUsage, MAX_ANSWER_MODELS, Tokens};
use crate::acp::forms::{CommandForm, InputCommand, RequestedCall};
use crate::acp::forms::{Activity, AskedForm, AskedProperty, Elicitation, KnownProperty};
use super::{known, mcp};

pub fn request_kind(method: &str) -> RequestKind {
    match method {
        "session/request_permission" => RequestKind::Permission,
        "terminal/create" => RequestKind::Terminal(TerminalMethod::Create),
        "terminal/output" => RequestKind::Terminal(TerminalMethod::Output),
        "terminal/wait_for_exit" => RequestKind::Terminal(TerminalMethod::Wait),
        "terminal/kill" => RequestKind::Terminal(TerminalMethod::Kill),
        "terminal/release" => RequestKind::Terminal(TerminalMethod::Release),
        "elicitation/create" => RequestKind::Elicitation,
        _ => RequestKind::Unoffered,
    }
}

/// The key of Claude's option preview in an option's `_meta`
/// (`agents-form-elicitation`, decision 2).
const OPTION_PREVIEW: &str = "_claude/askUserQuestionOption";

/// An `elicitation/create` request's params (OpenSpec change
/// `agents-form-elicitation`, decision 2), read by hand around the schema
/// crate's types: the scope first (a request scope is refused in any mode),
/// then the mode, then a form's schema, whose properties are walked in the
/// line's order (the crate's schema type sorts them) and each decoded as an
/// `ElicitationPropertySchema`. A number's bounds and default are taken
/// from the line as sent, so they go back as they came.
pub fn elicitation(params: Value) -> Result<Elicitation, BadParams> {
    let Value::Object(params) = params else {
        return Err(BadParams("params are not an object".into()));
    };
    let session_id = match (params.get("sessionId"), params.get("requestId")) {
        (Some(Value::String(session)), _) => session.clone(),
        (Some(_), _) => return Err(BadParams("sessionId is not a string".into())),
        (None, Some(_)) => return Ok(Elicitation::RequestScoped),
        (None, None) => return Err(BadParams::missing("sessionId")),
    };
    match params.get("mode") {
        Some(Value::String(mode)) if mode == "form" => {}
        Some(Value::String(mode)) if mode == "url" => return Ok(Elicitation::Url),
        Some(Value::String(mode)) => return Ok(Elicitation::OtherMode { mode: mode.clone() }),
        Some(_) => return Err(BadParams("mode is not a string".into())),
        None => return Err(BadParams::missing("mode")),
    }
    let message = params
        .get("message")
        .and_then(Value::as_str)
        .ok_or_else(|| BadParams::missing("message"))?
        .to_owned();
    let call = params.get("toolCallId").and_then(Value::as_str).map(str::to_owned);
    let Some(Value::Object(schema)) = params.get("requestedSchema") else {
        return Err(BadParams::missing("requestedSchema"));
    };
    let text = |key: &str| schema.get(key).and_then(Value::as_str).map(str::to_owned);
    let required = match schema.get("required") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(names)) => names.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        Some(_) => return Err(BadParams("required is not a list".into())),
    };
    let properties = match schema.get("properties") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Object(properties)) => properties
            .iter()
            .map(|(key, property)| {
                asked_property(property)
                    .map(|property| (key.clone(), property))
                    .map_err(|why| BadParams(format!("property {key:?}: {}", why.0)))
            })
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(BadParams("properties is not an object".into())),
    };
    Ok(Elicitation::Form(AskedForm {
        session_id,
        call,
        message,
        title: text("title"),
        description: text("description"),
        required,
        properties,
    }))
}

/// One property of a form's schema, in Brindle's words; a type it doesn't
/// show is [`AskedProperty::Unknown`], by its name.
fn asked_property(raw: &Value) -> Result<AskedProperty, BadParams> {
    let read = |error: serde_json::Error| BadParams::from_serde(&error);
    // A string format ACP v1 doesn't name is a kind Brindle can't check,
    // so the form is declined naming it, rather than refused as unreadable.
    if raw.get("type").and_then(Value::as_str) == Some("string")
        && let Some(format) = raw.get("format").and_then(Value::as_str)
        && !["email", "uri", "date", "date-time"].contains(&format)
    {
        return Ok(AskedProperty::Unknown { kind: format!("string ({format})") });
    }
    let property: acp::ElicitationPropertySchema = serde_json::from_value(raw.clone()).map_err(read)?;
    let custom = raw.get("_meta").map_or(AirRecord::Absent, air::custom_answer);
    let secret = raw.pointer("/_meta/codex/isSecret").and_then(Value::as_bool) == Some(true);
    let number = |key: &str| raw.get(key).and_then(Value::as_number).cloned();
    let count = |count: Option<u64>| count.map(|count| u32::try_from(count).unwrap_or(u32::MAX));
    let (title, description, kind) = match property {
        acp::ElicitationPropertySchema::String(string) => {
            let kind = match (string.one_of, string.enum_values) {
                (Some(options), _) => FieldKind::Single {
                    choices: options.into_iter().map(choice).collect(),
                    default: string.default,
                    other: None,
                },
                (None, Some(values)) => FieldKind::Single {
                    choices: values.into_iter().map(plain_choice).collect(),
                    default: string.default,
                    other: None,
                },
                (None, None) => FieldKind::Text {
                    format: string.format.and_then(text_format),
                    min_length: string.min_length,
                    max_length: string.max_length,
                    pattern: string.pattern,
                    default: string.default,
                },
            };
            (string.title, string.description, kind)
        }
        acp::ElicitationPropertySchema::Number(schema) => (
            schema.title,
            schema.description,
            FieldKind::Number {
                minimum: number("minimum"),
                maximum: number("maximum"),
                default: number("default"),
            },
        ),
        acp::ElicitationPropertySchema::Integer(schema) => (
            schema.title,
            schema.description,
            FieldKind::Integer {
                minimum: schema.minimum,
                maximum: schema.maximum,
                default: schema.default,
            },
        ),
        acp::ElicitationPropertySchema::Boolean(schema) => {
            (schema.title, schema.description, FieldKind::Boolean { default: schema.default })
        }
        acp::ElicitationPropertySchema::Array(schema) => {
            let choices = match schema.items {
                acp::MultiSelectItems::Titled(items) => items.options.into_iter().map(choice).collect(),
                acp::MultiSelectItems::String(items) => items.values.into_iter().map(plain_choice).collect(),
                acp::MultiSelectItems::Other(items) => {
                    return Ok(AskedProperty::Unknown { kind: format!("array of {}", items.type_) });
                }
                _ => return Ok(AskedProperty::Unknown { kind: "array".into() }),
            };
            (
                schema.title,
                schema.description,
                FieldKind::Multi {
                    choices,
                    min_items: count(schema.min_items),
                    max_items: count(schema.max_items),
                    default: schema.default.unwrap_or_default(),
                    other: None,
                },
            )
        }
        acp::ElicitationPropertySchema::Other(other) => return Ok(AskedProperty::Unknown { kind: other.type_ }),
        _ => {
            let kind = raw.get("type").and_then(Value::as_str).unwrap_or("unknown");
            return Ok(AskedProperty::Unknown { kind: kind.to_owned() });
        }
    };
    Ok(AskedProperty::Known(KnownProperty {
        title,
        description,
        kind,
        custom,
        secret,
    }))
}

/// A titled option, with Claude's preview when it is a string.
fn choice(option: acp::EnumOption) -> Choice {
    let preview = option
        .meta
        .as_ref()
        .and_then(|meta| meta.get(OPTION_PREVIEW))
        .and_then(|record| record.get("preview"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    Choice {
        value: option.value,
        title: option.title,
        description: option.description,
        preview,
    }
}

/// An untitled option: titled by its value.
fn plain_choice(value: String) -> Choice {
    Choice {
        title: value.clone(),
        value,
        description: None,
        preview: None,
    }
}

fn text_format(format: acp::StringFormat) -> Option<TextFormat> {
    match format {
        acp::StringFormat::Email => Some(TextFormat::Email),
        acp::StringFormat::Uri => Some(TextFormat::Uri),
        acp::StringFormat::Date => Some(TextFormat::Date),
        acp::StringFormat::DateTime => Some(TextFormat::DateTime),
        _ => None,
    }
}

/// A terminal request's params (OpenSpec change `agents-client-terminals`),
/// read through the schema crate's types.
pub fn terminal_request(method: TerminalMethod, params: Value) -> Result<TerminalRequest, BadParams> {
    let read = |error: serde_json::Error| BadParams::from_serde(&error);
    match method {
        TerminalMethod::Create => {
            let request: acp::CreateTerminalRequest = serde_json::from_value(params).map_err(read)?;
            Ok(TerminalRequest::Create(CreateTerminal {
                command: request.command,
                args: request.args,
                env: request
                    .env
                    .into_iter()
                    .map(|variable| (variable.name, variable.value))
                    .collect(),
                cwd: request
                    .cwd
                    .map(|cwd| cwd.to_string_lossy().into_owned()),
                limit: request.output_byte_limit,
            }))
        }
        TerminalMethod::Output => {
            let request: acp::TerminalOutputRequest = serde_json::from_value(params).map_err(read)?;
            Ok(TerminalRequest::Output {
                terminal: request.terminal_id.0.to_string(),
            })
        }
        TerminalMethod::Wait => {
            let request: acp::WaitForTerminalExitRequest =
                serde_json::from_value(params).map_err(read)?;
            Ok(TerminalRequest::Wait {
                terminal: request.terminal_id.0.to_string(),
            })
        }
        TerminalMethod::Kill => {
            let request: acp::KillTerminalRequest = serde_json::from_value(params).map_err(read)?;
            Ok(TerminalRequest::Kill {
                terminal: request.terminal_id.0.to_string(),
            })
        }
        TerminalMethod::Release => {
            let request: acp::ReleaseTerminalRequest = serde_json::from_value(params).map_err(read)?;
            Ok(TerminalRequest::Release {
                terminal: request.terminal_id.0.to_string(),
            })
        }
    }
}

/// The ACP session a request's or notification's params name
/// (`sessionId`), which a shared agent process's line is routed by
/// (OpenSpec change `agents-shared-process`, decision 4); `None` when it is
/// missing or not a string.
pub fn session_of(params: &Value) -> Option<String> {
    params.get("sessionId")?.as_str().map(str::to_owned)
}

/// Whether a request of `method` is a prompt, whose session's later update
/// shows the agent read it (decision 12).
pub fn is_prompt(method: &str) -> bool {
    method == "session/prompt"
}

pub fn notification_kind(method: &str) -> NotificationKind {
    match method {
        "session/update" => NotificationKind::SessionUpdate,
        "$/cancel_request" => NotificationKind::CancelRequest,
        "quota/status_update" => NotificationKind::Quota,
        "auth/status_update" | "_auth/status_update" => NotificationKind::AuthStatus,
        _ => NotificationKind::Other,
    }
}

/// `initialize`'s answer, read through the schema crate. `authMethods` is
/// left to [`auth_methods`], which reads it one method at a time, so a bad
/// method never costs the answer.
pub fn initialize_result(mut result: Value) -> Result<Initialized, BadParams> {
    if let Some(object) = result.as_object_mut() {
        object.remove("authMethods");
    }
    // Read by hand: the crate defines it only behind a feature Brindle
    // doesn't enable (`agents-session-info`, decision 8).
    let retitle = result
        .pointer("/agentCapabilities/sessionCapabilities/title")
        .is_some_and(Value::is_object);
    // So is `fork` (`unstable_session_fork`, off), and AIR's declaration
    // sits in the answer's own `_meta` (`agents-air-session-management`,
    // decision 2).
    let forks = result
        .pointer("/agentCapabilities/sessionCapabilities/fork")
        .is_some_and(Value::is_object);
    let air = result.get("_meta").map_or_else(AgentAir::default, air::agent_capabilities);
    // So is `quota` (`unstable_quota`, off; `agents-quota-status`).
    let quota = offers_quota(&result);
    // The adapters' own extension, beside the capabilities
    // (`agents-prompt-ghost-text-send-now`): `true` alone offers it.
    let steering = result.pointer("/_meta/steering/supported") == Some(&Value::Bool(true));
    // Antigravity's own, among its capabilities
    // (`agents-brindle-instructions`, decision 1).
    let instructions =
        result.pointer("/agentCapabilities/_meta/antigravity/systemPrompt/append") == Some(&Value::Bool(true));
    let response: acp::InitializeResponse =
        serde_json::from_value(result).map_err(|e| BadParams::from_serde(&e))?;
    let capabilities = &response.agent_capabilities;
    Ok(Initialized {
        protocol_version: response.protocol_version.as_u16(),
        continuation: Continuation::from_offers(
            capabilities.load_session,
            capabilities.session_capabilities.resume.is_some(),
        ),
        lists: capabilities.session_capabilities.list.is_some(),
        prompts: PromptSupport {
            embedded: capabilities.prompt_capabilities.embedded_context,
            images: capabilities.prompt_capabilities.image,
        },
        directories: capabilities.session_capabilities.additional_directories.is_some(),
        retitle,
        closes: capabilities.session_capabilities.close.is_some(),
        air,
        forks,
        quota,
        steering,
        instructions,
        agent: response.agent_info.map(|info| AgentInfo {
            name: info.name,
            title: info.title,
            version: info.version,
        }),
    })
}

/// Reads `initialize`'s `authMethods` by hand, one method at a time
/// (`agents-login` design decision 3), so one bad method never loses the
/// others:
///
/// - no `type`, or `"agent"`: [`LoginKind::Agent`];
/// - `"terminal"`: [`LoginKind::Terminal`] with its `args` and `env`, kept
///   only when Brindle advertised `auth.terminal` (`terminal_advertised`);
///   an agent that sends one anyway breaks ACP's MUST;
/// - any other `type`, a missing, empty or non-string `id` or `name`, an
///   `id` with a control character, malformed `args` or `env` (not a list of
///   strings, or not a map of strings; a control character, an empty key or
///   one with `=`), or one past a bound: left out and counted.
///
/// `_meta` is never read, so Zed's `terminal-auth` (Copilot's) is ignored.
/// No `authMethods`, or `null`, is no methods; one that isn't a list counts
/// as one left out.
pub fn auth_methods(result: &Value, terminal_advertised: bool) -> Methods {
    let mut read = Methods::default();
    let list = match result.get("authMethods") {
        None | Some(Value::Null) => return read,
        Some(Value::Array(list)) => list,
        Some(_) => {
            read.dropped = 1;
            return read;
        }
    };
    let mut len = 0usize;
    for method in list {
        let Some((method, cut)) = auth_method(method, terminal_advertised) else {
            read.dropped += 1;
            continue;
        };
        let encoded = serde_json::to_vec(&method).map_or(usize::MAX, |bytes| bytes.len());
        if read.methods.len() == MAX_LOGIN_METHODS
            || len.saturating_add(encoded) > MAX_LOGIN_METHODS_LEN
        {
            read.dropped += 1;
            continue;
        }
        len += encoded;
        read.cut += usize::from(cut);
        read.methods.push(method);
    }
    read
}

/// One method, and whether its description was cut; `None` when it is left
/// out.
fn auth_method(method: &Value, terminal_advertised: bool) -> Option<(LoginMethod, bool)> {
    let text = |key: &str| method.get(key).and_then(Value::as_str);
    let id = text("id").filter(|id| {
        !id.is_empty() && id.len() <= MAX_LOGIN_ID && !id.chars().any(char::is_control)
    })?;
    let name = text("name").filter(|name| !name.is_empty() && name.len() <= MAX_LOGIN_ID)?;
    let description = match method.get("description") {
        None | Some(Value::Null) => None,
        Some(Value::String(description)) => Some(description.as_str()),
        Some(_) => return None,
    };
    let kind = match method.get("type") {
        None | Some(Value::Null) => LoginKind::Agent,
        Some(Value::String(kind)) => match kind.as_str() {
            "agent" => LoginKind::Agent,
            "terminal" if terminal_advertised => LoginKind::Terminal {
                args: login_args(method.get("args"))?,
                env: login_env(method.get("env"))?,
            },
            _ => return None,
        },
        Some(_) => return None,
    };
    let (description, cut) = match description {
        Some(description) if description.len() > MAX_LOGIN_DESCRIPTION => {
            (Some(cut_to(description, MAX_LOGIN_DESCRIPTION)), true)
        }
        Some(description) => (Some(description.to_owned()), false),
        None => (None, false),
    };
    Some((
        LoginMethod {
            id: id.to_owned(),
            name: name.to_owned(),
            description,
            kind,
        },
        cut,
    ))
}

/// A word a terminal login passes on: bounded, with no control character.
fn login_word(word: &str) -> bool {
    word.len() <= MAX_LOGIN_ARG && !word.chars().any(char::is_control)
}

fn login_args(args: Option<&Value>) -> Option<Vec<String>> {
    let args = match args {
        None | Some(Value::Null) => return Some(Vec::new()),
        Some(args) => args.as_array()?,
    };
    if args.len() > MAX_LOGIN_ARGS {
        return None;
    }
    args.iter()
        .map(|arg| {
            arg.as_str()
                .filter(|arg| login_word(arg))
                .map(str::to_owned)
        })
        .collect()
}

fn login_env(env: Option<&Value>) -> Option<BTreeMap<String, String>> {
    let env = match env {
        None | Some(Value::Null) => return Some(BTreeMap::new()),
        Some(env) => env.as_object()?,
    };
    if env.len() > MAX_LOGIN_ARGS {
        return None;
    }
    env.iter()
        .map(|(key, value)| {
            let value = value.as_str()?;
            let key_ok = !key.is_empty() && !key.contains('=') && login_word(key);
            (key_ok && login_word(value)).then(|| (key.clone(), value.to_owned()))
        })
        .collect()
}

/// `text` cut to at most `limit` bytes at a character boundary.
fn cut_to(text: &str, limit: usize) -> String {
    let mut cut = limit.min(text.len());
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    text[..cut].to_owned()
}

/// ACP's error codes the core reads: authentication required (decision
/// 17), and an `initialize` refused for its version (decision 4).
const AUTH_REQUIRED: i64 = -32000;
const UNSUPPORTED_VERSION: i64 = -32022;
/// JSON-RPC's own: what a rewind to a cursor the agent no longer holds
/// answers (OpenSpec change `agents-air-session-management`, decision 4).
const INVALID_PARAMS: i64 = -32602;
/// ACP's quota exceeded, from its "Quotas and limits" RFD (OpenSpec change
/// `agents-quota-status`, decision 5).
const QUOTA_EXCEEDED: i64 = -32003;

/// What an error answer means: `-32000` is a login demand, `-32022` a
/// version refused, `-32003` a usage limit reached, anything else another
/// failure.
pub fn failure(error: &RpcError) -> Failure {
    match error.code {
        AUTH_REQUIRED => Failure::AuthRequired,
        UNSUPPORTED_VERSION => Failure::VersionRefused {
            supported: supported_versions(error),
        },
        INVALID_PARAMS => Failure::InvalidParams,
        QUOTA_EXCEEDED => quota_exceeded(error.data.as_ref()),
        _ => Failure::Other,
    }
}

/// A `-32003`'s `data` (`QuotaExceededErrorData`): each of `poolId`,
/// `meterId` and `resetsAt` when it is there and readable, a text within
/// [`MAX_QUOTA_TEXT`] and cleaned.
fn quota_exceeded(data: Option<&Value>) -> Failure {
    let text = |key: &str| {
        data.and_then(|data| data.get(key))
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty() && text.len() <= MAX_QUOTA_TEXT)
            .map(clean)
    };
    Failure::QuotaExceeded {
        pool: text("poolId"),
        meter: text("meterId"),
        resets_at: data
            .and_then(|data| data.get("resetsAt"))
            .and_then(Value::as_str)
            .and_then(parse_rfc3339),
    }
}

/// A quota snapshot (`quota/status_update`'s params, `quota/status`'s
/// result) read by hand into the model, field by field (OpenSpec change
/// `agents-quota-status`, decisions 2 and 3), at `observed_at` by the
/// server's clock. Anything but an object holding a `pools` list is
/// unreadable. A pool or meter without its id, with a known field of the
/// wrong type, or past [`MAX_QUOTA_POOLS`] or [`MAX_QUOTA_METERS`], is left
/// out and counted in `omitted`, as is an optional text past
/// [`MAX_QUOTA_TEXT`]; every key ACP doesn't define (`_meta` included) is
/// kept as sent; the last pools go, counted, while the snapshot encodes
/// past [`MAX_QUOTA`]. `null` is absent, as ACP says.
pub fn quota_snapshot(params: &Value, observed_at: u64) -> QuotaRead {
    let Some(object) = params.as_object() else {
        return QuotaRead::Unreadable;
    };
    let Some(pools) = object.get("pools").and_then(Value::as_array) else {
        return QuotaRead::Unreadable;
    };
    let mut omitted: u32 = 0;
    let mut kept = Vec::new();
    for pool in pools {
        if kept.len() == MAX_QUOTA_POOLS {
            omitted = omitted.saturating_add(1);
            continue;
        }
        match quota_pool(pool, &mut omitted) {
            Some(pool) => kept.push(pool),
            None => omitted = omitted.saturating_add(1),
        }
    }
    let extra: Map<String, Value> = object.iter().filter(|(key, _)| *key != "pools").map(|(key, value)| (key.clone(), value.clone())).collect();
    let mut snapshot = QuotaSnapshot {
        source: QuotaSource::Acp,
        observed_at,
        pools: Vec::new(),
        extra,
        omitted,
    };
    if encoded_len(&snapshot) + QUOTA_RESERVE > MAX_QUOTA && !snapshot.extra.is_empty() {
        snapshot.omitted = snapshot.omitted.saturating_add(u32::try_from(snapshot.extra.len()).unwrap_or(u32::MAX));
        snapshot.extra.clear();
    }
    snapshot.pools = within_quota(kept, encoded_len(&snapshot), &mut snapshot.omitted);
    // Each part was measured alone; what joins them is within the
    // reserve, so this only guards the sum.
    while encoded_len(&snapshot) > MAX_QUOTA && snapshot.pools.pop().is_some() {
        snapshot.omitted = snapshot.omitted.saturating_add(1);
    }
    QuotaRead::Read(snapshot)
}

/// What a snapshot's parts take beside their own encodings: a pool's
/// `"meters":[]` and the commas, with room to spare.
const QUOTA_RESERVE: usize = 64;

/// `pools` in order while the snapshot, `base` bytes without them, stays
/// within [`MAX_QUOTA`]: each pool and meter measured once, and from the
/// first that doesn't fit, it and everything after it left out and
/// counted (a pool with its meters as one), so the last go.
fn within_quota(pools: Vec<QuotaPool>, base: usize, omitted: &mut u32) -> Vec<QuotaPool> {
    let mut spent = base;
    let mut kept: Vec<QuotaPool> = Vec::new();
    let mut full = false;
    for mut pool in pools {
        if full {
            *omitted = omitted.saturating_add(1);
            continue;
        }
        let meters = std::mem::take(&mut pool.meters);
        let shell = serde_json::to_vec(&pool).map_or(usize::MAX, |bytes| bytes.len()).saturating_add(QUOTA_RESERVE);
        if spent.saturating_add(shell) > MAX_QUOTA {
            full = true;
            *omitted = omitted.saturating_add(1);
            continue;
        }
        spent += shell;
        for meter in meters {
            let len = serde_json::to_vec(&meter).map_or(usize::MAX, |bytes| bytes.len()).saturating_add(1);
            if full || spent.saturating_add(len) > MAX_QUOTA {
                full = true;
                *omitted = omitted.saturating_add(1);
                continue;
            }
            spent += len;
            pool.meters.push(meter);
        }
        kept.push(pool);
    }
    kept
}

fn encoded_len(snapshot: &QuotaSnapshot) -> usize {
    serde_json::to_vec(snapshot).map_or(usize::MAX, |bytes| bytes.len())
}

/// The fields ACP defines for a pool, which aren't kept in its `extra`.
const POOL_FIELDS: [&str; 6] = ["poolId", "label", "description", "url", "state", "meters"];

/// The fields ACP defines for a meter.
const METER_FIELDS: [&str; 10] =
    ["meterId", "label", "usedPercent", "used", "limit", "remaining", "unit", "window", "resetsAt", "status"];

/// An id: a non-empty string within [`MAX_QUOTA_TEXT`], cleaned as a
/// refusal's ids are ([`quota_exceeded`]), so a refusal names the pool and
/// meter the snapshot holds, and no raw agent text reaches the zone where
/// an id stands in for a missing label.
fn quota_id(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty() && id.len() <= MAX_QUOTA_TEXT)
        .map(clean)
}

/// An optional text: absent or `null` is none; a string within
/// [`MAX_QUOTA_TEXT`] is kept cleaned; a longer one is left out and
/// counted; any other value is `Err`.
fn quota_text(value: Option<&Value>, omitted: &mut u32) -> Result<Option<String>, ()> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.len() <= MAX_QUOTA_TEXT => Ok(Some(clean(text))),
        Some(Value::String(_)) => {
            *omitted = omitted.saturating_add(1);
            Ok(None)
        }
        Some(_) => Err(()),
    }
}

/// The keys of `object` that aren't in `known`, as sent.
fn unknown_keys(object: &Map<String, Value>, known: &[&str]) -> Map<String, Value> {
    object
        .iter()
        .filter(|(key, _)| !known.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

fn quota_pool(pool: &Value, omitted: &mut u32) -> Option<QuotaPool> {
    let object = pool.as_object()?;
    let id = quota_id(object.get("poolId"))?;
    let label = quota_text(object.get("label"), omitted).ok()?;
    let description = quota_text(object.get("description"), omitted).ok()?;
    let url = quota_text(object.get("url"), omitted).ok()?;
    let state = quota_text(object.get("state"), omitted)
        .ok()?
        .map_or(PoolState::Unstated, |state| PoolState::from_acp(&state));
    let meters = match object.get("meters") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(meters)) => {
            let mut kept = Vec::new();
            for meter in meters {
                if kept.len() == MAX_QUOTA_METERS {
                    *omitted = omitted.saturating_add(1);
                    continue;
                }
                match quota_meter(meter, omitted) {
                    Some(meter) => kept.push(meter),
                    None => *omitted = omitted.saturating_add(1),
                }
            }
            kept
        }
        Some(_) => return None,
    };
    Some(QuotaPool {
        id,
        label,
        description,
        url,
        state,
        meters,
        extra: unknown_keys(object, &POOL_FIELDS),
    })
}

/// An amount: absent or `null` is none, a JSON number at least 0 in
/// billionths (a negative one is none), any other value `Err`.
fn quota_amount(value: Option<&Value>) -> Result<Option<Nano>, ()> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => Ok(crate::usage::Nano::from_decimal(&number.to_string()).map(|nano| Nano::new(nano.get()))),
        Some(_) => Err(()),
    }
}

fn quota_meter(meter: &Value, omitted: &mut u32) -> Option<QuotaMeter> {
    let object = meter.as_object()?;
    let id = quota_id(object.get("meterId"))?;
    let label = quota_text(object.get("label"), omitted).ok()?;
    let percent = match object.get("usedPercent") {
        None | Some(Value::Null) => None,
        Some(Value::Number(number)) => Some(number.as_f64().and_then(Share::of_percent)?),
        Some(_) => return None,
    };
    let used = quota_amount(object.get("used")).ok()?;
    let limit = quota_amount(object.get("limit")).ok()?;
    let remaining = quota_amount(object.get("remaining")).ok()?;
    let unit = quota_text(object.get("unit"), omitted).ok()?.map(|unit| Unit::parse(&unit));
    let window = quota_text(object.get("window"), omitted)
        .ok()?
        .map_or(WindowLength::Unstated, |window| WindowLength::parse(&window));
    let resets_at = match object.get("resetsAt") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => parse_rfc3339(text),
        Some(_) => return None,
    };
    let status = quota_text(object.get("status"), omitted)
        .ok()?
        .map_or(MeterStatus::Unstated, |status| MeterStatus::from_acp(&status));
    let share = percent.or_else(|| Share::of_amounts(used?, limit?));
    let mut extra = unknown_keys(object, &METER_FIELDS);
    let stated = used.is_some() || limit.is_some() || remaining.is_some();
    let amounts = match unit {
        Some(unit) if stated => Some(Amounts {
            used_nano: used,
            limit_nano: limit,
            remaining_nano: remaining,
            unit,
        }),
        // An amount is never kept without its unit, nor a unit without an
        // amount: what the agent sent stays as sent.
        Some(_) | None => {
            for key in ["used", "limit", "remaining", "unit"] {
                if let Some(value) = object.get(key).filter(|value| !value.is_null()) {
                    extra.insert(key.to_owned(), value.clone());
                }
            }
            None
        }
    };
    Some(QuotaMeter {
        id,
        label,
        window,
        share,
        amounts,
        resets_at,
        status,
        extra,
    })
}

/// An auth status's login (OpenSpec change `agents-billing-plan`, decision
/// 1), read by hand from either form, told apart by its shape:
///
/// - `_auth/status_update`'s `authStatus`: its `kind`, `label` and
///   `account.plan`;
/// - `auth/status_update`'s `state` and `accounts`: the first account that
///   is `active`, else the first, its `label` and what claude-agent-acp
///   adds in `_meta.claudeCode` (`kind`, `plan`). With no kind, a `state`
///   of `unauthenticated` is no login, and any other says nothing of it.
///
/// Nothing else is taken: not the email, the organization or the user's
/// name, and not a key Brindle doesn't know, which may be another of them.
/// A kind, label or plan that holds one of them ([`Account::text`]) is
/// left out too. `None` for a status that isn't one of these shapes, which
/// changes nothing.
pub fn auth_status(params: &Value) -> Option<Login> {
    let object = params.as_object()?;
    let account = Account::of(params);
    if let Some(status) = object.get("authStatus") {
        let status = status.as_object()?;
        return Some(Login {
            kind: account.kind(status.get("kind"))?,
            plan: account.text(status.get("account").and_then(|account| account.get("plan"))),
            label: account.text(status.get("label")),
        });
    }
    let state = object.get("state")?.as_str()?;
    let accounts = match object.get("accounts") {
        None | Some(Value::Null) => &[][..],
        Some(accounts) => accounts.as_array()?.as_slice(),
    };
    let active = |account: &&Value| account.get("active").and_then(Value::as_bool) == Some(true);
    let used = accounts.iter().find(active).or(accounts.first());
    let claude = used.and_then(|used| used.pointer("/_meta/claudeCode"));
    let field = |key: &str| claude.and_then(|claude| claude.get(key));
    let mut kind = account.kind(field("kind"))?;
    if kind == AccountKind::Unstated && state == "unauthenticated" {
        kind = AccountKind::None;
    }
    Some(Login {
        kind,
        plan: account.text(field("plan")),
        label: account.text(used.and_then(|used| used.get("label"))),
    })
}

/// Whose text a key of an auth status holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Whose {
    /// An email or an organization's name: its words alone say little
    /// (`Example Team`), so it is compared whole.
    Whole,
    /// A person's name or user name, whose every word may be theirs.
    Person,
}

impl Whose {
    /// What `key` holds, inside a value of `outer`'s: any key that says
    /// email, organization, name or user, whatever its case and the words
    /// beside it (`emailAddress`, `orgName`, `displayName`). A key that says
    /// plan, type or kind (`plan`, `planName`, `organizationType`,
    /// `user.type`) inside one is still the login's own.
    fn of(key: &str, outer: Option<Whose>) -> Option<Whose> {
        let key = key.to_ascii_lowercase();
        if ["plan", "type", "kind"].iter().any(|says| key.contains(says)) {
            return None;
        }
        if key.contains("email") || key.contains("org") {
            return Some(Whose::Whole);
        }
        let person = key.contains("name") || key.contains("user");
        outer.or(person.then_some(Whose::Person))
    }
}

/// The least letters a word of a person's name, or a login name, has to be
/// looked for among a text's words: shorter ones are in too many.
const NAME_LETTERS: usize = 3;

/// The least letters and digits an account's whole text has to be looked
/// for inside a text's words, not only as words of it.
const WHOLE_INSIDE: usize = 6;

/// What an auth status says of who is behind its accounts, held only while
/// it is read: a text that repeats any of it isn't kept. Everything is
/// compared by its letters and digits alone, in lower case, so neither
/// spacing, punctuation nor a control character hides it.
#[derive(Default)]
struct Account {
    /// Every text of the account ([`Whose`]), at any depth.
    whole: Vec<String>,
    /// The words of the person's names, and each email's login name, with
    /// and without what follows a `+`.
    words: Vec<String>,
    /// The login names too short to be one of [`Account::words`].
    short_logins: Vec<String>,
}

impl Account {
    fn of(params: &Value) -> Account {
        let mut account = Account::default();
        account.collect(params, None);
        account
    }

    /// Takes the texts of `value`, all of them `whose` when that is said.
    fn collect(&mut self, value: &Value, whose: Option<Whose>) {
        match value {
            Value::Object(object) => {
                for (key, inner) in object {
                    self.collect(inner, Whose::of(key, whose));
                }
            }
            Value::Array(items) => {
                for item in items {
                    self.collect(item, whose);
                }
            }
            Value::String(text) => {
                if let Some(whose) = whose {
                    self.take(text, whose);
                }
            }
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
    }

    fn take(&mut self, text: &str, whose: Whose) {
        let long = |word: &String| word.chars().filter(|c| c.is_alphabetic()).count() >= NAME_LETTERS;
        if let Some((login, _)) = text.split_once('@') {
            let untagged = login.split('+').next().unwrap_or(login);
            let logins = [login, untagged].map(|login| words(login).concat());
            let (joined, short): (Vec<_>, Vec<_>) = logins.into_iter().filter(|login| !login.is_empty()).partition(long);
            self.words.extend(joined);
            self.short_logins.extend(short);
            // A dotted login holds the person's own words too (`jane.doe`).
            self.words.extend(words(untagged).into_iter().filter(long));
        }
        let words = words(text);
        let whole = words.concat();
        if !whole.is_empty() {
            self.whole.push(whole);
        }
        match whose {
            Whose::Person => self.words.extend(words.into_iter().filter(long)),
            Whose::Whole => {}
        }
    }

    /// Whether `text` says who is behind the account: it holds one of its
    /// texts, a login name or a word of the person's name, or something
    /// like an email address.
    fn names(&self, text: &str) -> bool {
        let address = text.split_whitespace().any(|word| word.split_once('@').is_some_and(|(login, host)| !login.is_empty() && !host.is_empty()));
        let words = words(text);
        let all = words.concat();
        let whole = |held: &String| spelled(&words, held) || held.chars().count() >= WHOLE_INSIDE && all.contains(held.as_str());
        address
            || self.whole.iter().any(whole)
            || self.words.iter().any(|word| spelled(&words, word))
            || self.short_logins.contains(&all)
    }

    /// A text of the login, bounded as the ledger keeps it: none when it is
    /// missing, empty, not a text, or [`Account::names`] who is behind it,
    /// past the bound too, so a name cut there isn't half kept.
    fn text(&self, value: Option<&Value>) -> Option<String> {
        value.and_then(Value::as_str).filter(|text| !text.trim().is_empty() && !self.names(text)).map(bounded)
    }

    /// A login's kind: absent or null is unstated, as is one that names who
    /// is behind it, and one that isn't a text makes the status unreadable.
    fn kind(&self, value: Option<&Value>) -> Option<AccountKind> {
        let Some(value) = value.filter(|value| !value.is_null()) else {
            return Some(AccountKind::Unstated);
        };
        Some(match value.as_str()? {
            "account" => AccountKind::Subscription,
            "api_key" => AccountKind::ApiKey,
            "external" => AccountKind::External,
            "gateway" => AccountKind::Gateway,
            "none" => AccountKind::None,
            _ => self.text(Some(value)).map_or(AccountKind::Unstated, AccountKind::from),
        })
    }
}

/// The words of `text`, its runs of letters and digits, in lower case.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_owned).collect()
}

/// Whether some of `words`, one or several in a row, spell `sought`:
/// `example org` and `exampleorg` spell `exampleorg`, `exampleorgs` doesn't.
fn spelled(words: &[String], sought: &str) -> bool {
    (0..words.len()).any(|at| {
        let mut rest = sought;
        for word in &words[at..] {
            match rest.strip_prefix(word.as_str()) {
                Some("") => return true,
                Some(more) => rest = more,
                None => return false,
            }
        }
        false
    })
}

/// Whether `initialize` offered the quota channel: `agentCapabilities
/// .quota` an object (anything else, `true` included, is not offered).
fn offers_quota(result: &Value) -> bool {
    result.pointer("/agentCapabilities/quota").is_some_and(Value::is_object)
}

/// The versions a `-32022` says the agent supports: `None` when its
/// `data.supported` is missing, empty or not a list of versions.
fn supported_versions(error: &RpcError) -> Option<Vec<u16>> {
    let supported = error.data.as_ref()?.get("supported")?.as_array()?;
    let versions = supported
        .iter()
        .map(|version| version.as_u64().and_then(|v| u16::try_from(v).ok()))
        .collect::<Option<Vec<u16>>>()?;
    (!versions.is_empty()).then_some(versions)
}

pub fn new_session_result(result: Value) -> Result<NewSession, BadParams> {
    let offered = start_options(&result);
    let response: acp::NewSessionResponse =
        serde_json::from_value(result).map_err(|e| BadParams::from_serde(&e))?;
    Ok(NewSession {
        session_id: response.session_id.0.to_string(),
        offered,
    })
}

/// `session/list`'s answer (`{sessions: [{sessionId, cwd, title?,
/// updatedAt?}], nextCursor?}`), read by hand one entry at a time
/// (`agents-session-list` decision 2), so an unreadable entry (not an
/// object, no string `sessionId` or `cwd`) is counted and the others kept.
/// A `title` or `updatedAt` that isn't a string reads as none, and so does
/// a `nextCursor`. An answer that isn't an object, or whose `sessions`
/// isn't a list, is unreadable as a whole.
pub fn list_result(result: &Value) -> Result<Listing, BadParams> {
    let sessions = result
        .get("sessions")
        .and_then(Value::as_array)
        .ok_or_else(|| BadParams::missing("sessions"))?;
    let text = |entry: &Value, key: &str| entry.get(key).and_then(Value::as_str).map(str::to_owned);
    let mut listing = Listing {
        next: text(result, "nextCursor"),
        ..Listing::default()
    };
    for entry in sessions {
        match (text(entry, "sessionId"), text(entry, "cwd")) {
            (Some(id), Some(cwd)) => listing.rows.push(ListedRow::Read(Listed {
                id,
                cwd,
                title: text(entry, "title"),
                updated: text(entry, "updatedAt"),
                // The row's AIR record (`agents-air-session-management`,
                // decision 8): one that can't be read costs only itself.
                air: entry.get("_meta").and_then(|meta| air::list_row(meta).read()).unwrap_or_default(),
            })),
            (None, _) | (_, None) => listing.rows.push(ListedRow::Unreadable),
        }
    }
    Ok(listing)
}

/// That `session/resume` succeeded: its result has nothing the reducer
/// reads, but must be an object the schema crate accepts.
fn resume_result(result: Value) -> Result<(), BadParams> {
    let _: acp::ResumeSessionResponse =
        serde_json::from_value(result).map_err(|e| BadParams::from_serde(&e))?;
    Ok(())
}

/// That `session/load` succeeded, as [`resume_result`] for `session/resume`.
/// The replay came before it, as `session/update` notifications.
fn load_result(result: Value) -> Result<(), BadParams> {
    let _: acp::LoadSessionResponse =
        serde_json::from_value(result).map_err(|e| BadParams::from_serde(&e))?;
    Ok(())
}

/// Why the turn a `session/prompt` result ends, read from `stopReason`
/// itself: a reason Brindle doesn't know keeps its name. Its `_meta`'s AIR
/// failure record (OpenSpec change `agents-air-extensions`, decision 7) is
/// read beside it.
pub fn prompt_result(result: &Value) -> Result<Answered, BadParams> {
    let name = result
        .get("stopReason")
        .and_then(Value::as_str)
        .ok_or_else(|| BadParams::missing("stopReason"))?;
    let stop = match name {
        "end_turn" => StopReason::EndTurn,
        "max_tokens" => StopReason::MaxTokens,
        "max_turn_requests" => StopReason::MaxTurnRequests,
        "refusal" => StopReason::Refusal,
        "cancelled" => StopReason::Cancelled,
        other => StopReason::Other {
            name: other.to_owned(),
        },
    };
    let failure = result.get("_meta").map_or(AirRecord::Absent, air::session_failure);
    let usage = answer_usage(result);
    Ok(Answered { stop, failure, usage })
}

/// A prompt answer's `usage` and `_meta.quota.model_usage`
/// (`agents-usage-ledger`, decision 6), tolerant per field: a field that
/// isn't a non-negative whole number is absent and counted in `odd`, and
/// so is a `usage` that isn't an object or a model entry without a model
/// name and a `token_count` object; an answer without either reports
/// none (`railway R5`). ACP's `usage` names `cachedReadTokens`,
/// `cachedWriteTokens` and `thoughtTokens`; the adapters' `token_count`
/// names `cachedInputTokens`, `reasoningOutputTokens`, and the cache
/// write `cachedWriteTokens` (Claude's) or `cacheWriteInputTokens`
/// (Codex's).
fn answer_usage(result: &Value) -> AnswerUsage {
    let mut odd = 0u64;
    let tokens = match result.get("usage") {
        None | Some(Value::Null) => None,
        Some(Value::Object(usage)) => Some(Tokens {
            input: count(usage, &["inputTokens"], &mut odd),
            output: count(usage, &["outputTokens"], &mut odd),
            cache_read: count(usage, &["cachedReadTokens"], &mut odd),
            cache_write: count(usage, &["cachedWriteTokens"], &mut odd),
            thinking: count(usage, &["thoughtTokens"], &mut odd),
        }),
        Some(Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_)) => {
            odd += 1;
            None
        }
    };
    let mut models = Vec::new();
    let listed = result.get("_meta").and_then(|meta| meta.get("quota")).and_then(|quota| quota.get("model_usage"));
    match listed {
        None | Some(Value::Null) => {}
        Some(Value::Array(entries)) => {
            for entry in entries {
                let model = entry.get("model").and_then(Value::as_str);
                let Some((model, Value::Object(counts))) = model.zip(entry.get("token_count")) else {
                    odd += 1;
                    continue;
                };
                if models.len() == MAX_ANSWER_MODELS {
                    odd += 1;
                    continue;
                }
                let tokens = Tokens {
                    input: count(counts, &["inputTokens"], &mut odd),
                    output: count(counts, &["outputTokens"], &mut odd),
                    cache_read: count(counts, &["cachedInputTokens"], &mut odd),
                    cache_write: count(counts, &["cachedWriteTokens", "cacheWriteInputTokens"], &mut odd),
                    thinking: count(counts, &["reasoningOutputTokens"], &mut odd),
                };
                models.push((model.to_owned(), tokens));
            }
        }
        Some(Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_)) => odd += 1,
    }
    AnswerUsage { tokens, models, odd }
}

/// The first of `keys` present in `object`, when it is a non-negative
/// whole number; `null` is absent, and one of another type is absent and
/// counted in `odd`.
fn count(object: &Map<String, Value>, keys: &[&str], odd: &mut u64) -> Option<u64> {
    let value = keys.iter().find_map(|key| object.get(*key)).filter(|value| !value.is_null())?;
    let read = value.as_u64();
    if read.is_none() {
        *odd += 1;
    }
    read
}

pub fn session_update(mut params: Value) -> Result<SessionUpdate, BadParams> {
    let session_id = params
        .get("sessionId")
        .and_then(Value::as_str)
        .ok_or_else(|| BadParams::missing("sessionId"))?
        .to_owned();
    let is_bare = known::is_bare_update(&params);
    let update = params
        .get_mut("update")
        .filter(|update| update.is_object())
        .map(Value::take)
        .ok_or_else(|| BadParams::missing("update"))?;
    let kind = update
        .get("sessionUpdate")
        .and_then(Value::as_str)
        .ok_or_else(|| BadParams::missing("sessionUpdate"))?
        .to_owned();
    let update = match kind.as_str() {
        "user_message_chunk" => {
            let message = message_id(&update);
            Update::UserChunk {
                content: chunk(update)?,
                message,
            }
        }
        "agent_message_chunk" => {
            // AIR's message phase (`agents-air-codex`, decision 2): an
            // unknown or unreadable one costs only the phase.
            let phase = update.get("_meta").and_then(|meta| air::message_phase(meta).read());
            let message = message_id(&update);
            Update::AgentChunk {
                content: chunk(update)?,
                phase,
                message,
            }
        }
        "agent_thought_chunk" => {
            let message = message_id(&update);
            Update::ThoughtChunk {
                content: chunk(update)?,
                message,
            }
        }
        // ACP's session cursors (`agents-air-session-management`, decision
        // 3): one Brindle can't read is ignored, never a failure.
        "cursor_update" => cursor(&update).map_or(Update::Ignored { kind }, Update::Cursor),
        "tool_call" => {
            let mut call = tool_call(update)?;
            call.detail.odd |= !is_bare;
            Update::ToolCall(call)
        }
        "tool_call_update" => {
            let mut change = tool_change(update)?;
            change.detail.odd |= !is_bare;
            Update::ToolChanged(change)
        }
        "session_info_update" => Update::SessionInfo(session_info(update)),
        "available_commands_update" => commands(&update)?,
        "config_option_update" => options_update(&update)?,
        "current_mode_update" => current_mode(&update)?,
        "usage_update" => Update::Usage(usage(update)?),
        "plan" => Update::Plan(unnamed_plan(&update)?),
        "plan_update" => Update::Plan(plan_update(&update)),
        "plan_removed" => Update::Plan(plan_removed(&update)),
        "compaction_update" => Update::Compaction(compaction(update)?),
        "compaction_summary_chunk" => compaction_chunk(update)?,
        "prompt_suggestions_update" => match standard_suggestion(&update) {
            Some(text) => Update::Suggested {
                text,
                from: SuggestionForm::Standard,
            },
            None => Update::Ignored { kind },
        },
        // AIR's background work (`agents-air-background-work`, decisions 2,
        // 4 and 7), read by hand: one that doesn't read is unreadable,
        // never a bad line.
        "subagent_spawned" => background(BackgroundKind::SubagentSpawned, subagent_spawned(&update)),
        "subagent_state_update" => background(BackgroundKind::SubagentState, subagent_state(&update)),
        "async_task_spawned" => background(BackgroundKind::TaskSpawned, task_spawned(&update)),
        "async_task_progress" => background(BackgroundKind::TaskProgress, task_progress(&update)),
        "async_task_state_update" => background(BackgroundKind::TaskState, task_state(&update)),
        // ACP's session notices (`agents-remote-control`, decision 1): one
        // that says nothing is ignored.
        "notice" => notice(&update).map_or(Update::Ignored { kind }, Update::Notice),
        _ => Update::Ignored { kind },
    };
    Ok(SessionUpdate { session_id, update })
}

fn background(kind: BackgroundKind, read: Option<Update>) -> Update {
    read.unwrap_or(Update::Unreadable { kind })
}

/// A background-work id (a child session's, a task's, a tool call's): a
/// non-empty string, kept whole, since a cut id would name another.
fn background_id(update: &Value, key: &str) -> Option<String> {
    update
        .get(key)
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

/// An optional string field: `Ok(None)` when absent or `null`, `Err` when
/// another type.
fn optional_field(update: &Value, key: &str) -> Result<Option<String>, ()> {
    match update.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_)) => Err(()),
    }
}

/// An optional id field: as [`optional_field`], an empty one unreadable.
fn optional_id(update: &Value, key: &str) -> Result<Option<String>, ()> {
    match optional_field(update, key)? {
        Some(id) if id.is_empty() => Err(()),
        id => Ok(id),
    }
}

/// `subagent_spawned { subagentSessionId, name, task, prompt?,
/// capabilities }`: the capabilities are always empty in the draft and
/// aren't read.
fn subagent_spawned(update: &Value) -> Option<Update> {
    Some(Update::SubagentSpawned(SpawnForm {
        child: background_id(update, "subagentSessionId")?,
        name: update.get("name")?.as_str()?.to_owned(),
        task: update.get("task")?.as_str()?.to_owned(),
        prompt: optional_field(update, "prompt").ok()?,
    }))
}

/// `subagent_state_update { subagentSessionId, state }`: the draft's four
/// ends, another as `Other` by its name.
fn subagent_state(update: &Value) -> Option<Update> {
    let child = background_id(update, "subagentSessionId")?;
    let end = match update.get("state")?.as_str()? {
        "" => return None,
        "completed" => ChildEnd::Completed,
        "failed" => ChildEnd::Failed,
        "cancelled" => ChildEnd::Cancelled,
        "disconnected" => ChildEnd::Disconnected,
        other => ChildEnd::Other { name: other.to_owned() },
    };
    Some(Update::SubagentState { child, end })
}

/// `async_task_spawned { asyncTaskId, name, taskType, description?,
/// showInTranscript, canStop, outputFilePath?, toolCallId? }`: an unknown
/// `taskType` is `Other` by its name; a missing `canStop` can't stop.
fn task_spawned(update: &Value) -> Option<Update> {
    let kind = match update.get("taskType")?.as_str()? {
        "" => return None,
        "shell" => TaskKind::Shell,
        "workflow" => TaskKind::Workflow,
        "monitor" => TaskKind::Monitor,
        "task" => TaskKind::Task,
        "turn" => TaskKind::Turn,
        other => TaskKind::Other { name: other.to_owned() },
    };
    let stoppable = match update.get("canStop") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(stoppable)) => *stoppable,
        Some(Value::Number(_) | Value::String(_) | Value::Array(_) | Value::Object(_)) => return None,
    };
    Some(Update::TaskSpawned(TaskForm {
        id: background_id(update, "asyncTaskId")?,
        name: update.get("name")?.as_str()?.to_owned(),
        kind,
        description: optional_field(update, "description").ok()?,
        output: optional_field(update, "outputFilePath").ok()?,
        call: optional_id(update, "toolCallId").ok()?,
        stoppable,
    }))
}

/// `async_task_progress { asyncTaskId, …only the changed fields }`.
fn task_progress(update: &Value) -> Option<Update> {
    Some(Update::TaskProgress(ProgressForm {
        id: background_id(update, "asyncTaskId")?,
        description: optional_field(update, "description").ok()?,
        summary: optional_field(update, "summary").ok()?,
        output: optional_field(update, "outputFilePath").ok()?,
        call: optional_id(update, "toolCallId").ok()?,
    }))
}

/// `async_task_state_update { asyncTaskId, state, summary? }`: a state
/// Brindle doesn't know leaves the task as it was (decision 7), so it is
/// unreadable.
fn task_state(update: &Value) -> Option<Update> {
    let state = match update.get("state")?.as_str()? {
        "running" => TaskState::Running,
        "paused" => TaskState::Paused,
        "completed" => TaskState::Completed,
        "failed" => TaskState::Failed,
        "stopped" => TaskState::Stopped,
        _ => return None,
    };
    Some(Update::TaskState {
        id: background_id(update, "asyncTaskId")?,
        state,
        summary: optional_field(update, "summary").ok()?,
    })
}

/// An ACP entity id Brindle keeps (`agents-air-session-management`,
/// decision 3: a chunk's `messageId`, a cursor's id, an anchor's id): a
/// non-empty string of at most `MAX_CURSOR_ID` bytes with no control
/// character, else none, since a cut id would name another entity.
fn entity_id(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty() && id.len() <= MAX_CURSOR_ID && !id.chars().any(char::is_control))
        .map(str::to_owned)
}

/// A chunk's `messageId` (ACP's message ids), read by hand from the raw
/// JSON: the schema crate's `ContentChunk` keeps it behind a feature that
/// stays off. A missing or unreadable one is none, and the chunk stays.
fn message_id(update: &Value) -> Option<String> {
    entity_id(update.get("messageId"))
}

/// `cursor_update {cursorId, capabilities?, anchor?}` (ACP's session
/// cursors RFD, behind the schema crate's `unstable_session_cursors`, which
/// stays off), read by hand: `None` when it has no readable `cursorId`, or
/// capabilities that are neither an object, `null` nor left out. An anchor
/// that can't be placed is no anchor.
fn cursor(update: &Value) -> Option<Cursor> {
    let id = entity_id(update.get("cursorId"))?;
    let uses = match update.get("capabilities") {
        None => Patch::Keep,
        Some(Value::Null) => Patch::Clear,
        Some(Value::Object(capabilities)) => {
            let allows = |name: &str| capabilities.get(name).is_some_and(Value::is_object);
            Patch::Set(CursorUses {
                fork: allows("fork"),
                rewind: allows("rewind"),
            })
        }
        Some(Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_)) => return None,
    };
    Some(Cursor {
        id,
        anchor: update.get("anchor").and_then(anchor),
        uses,
    })
}

/// A cursor's anchor `{type, <id>, position}`: the id is the type's own
/// field (`messageId`, `toolCallId` or `compactionId`). Another type or
/// position, or no readable id, can't be placed.
fn anchor(anchor: &Value) -> Option<Anchor> {
    let (kind, field) = match anchor.get("type")?.as_str()? {
        "user_message" => (AnchorKind::UserMessage, "messageId"),
        "agent_message" => (AnchorKind::AgentMessage, "messageId"),
        "agent_thought" => (AnchorKind::AgentThought, "messageId"),
        "session_message" => (AnchorKind::SessionMessage, "messageId"),
        "tool_call" => (AnchorKind::ToolCall, "toolCallId"),
        "compaction" => (AnchorKind::Compaction, "compactionId"),
        _ => return None,
    };
    let position = match anchor.get("position")?.as_str()? {
        "before" => Position::Before,
        "after" => Position::After,
        _ => return None,
    };
    Some(Anchor {
        kind,
        id: entity_id(anchor.get(field))?,
        position,
    })
}

/// `compaction_update` (OpenSpec change `agents-air-extensions`, decision
/// 11), through the schema crate's type: a status v1 doesn't name keeps
/// its name; `summary` and `error` keep, clear or set (an empty summary
/// clears); the facts come from `_meta`'s AIR record, read first.
fn compaction(update: Value) -> Result<CompactionForm, BadParams> {
    let facts = update
        .get("_meta")
        .map_or(AirRecord::Absent, air::context_compaction);
    let update: acp::CompactionUpdate =
        serde_json::from_value(update).map_err(|e| BadParams::from_serde(&e))?;
    let summary = match update.summary {
        MaybeUndefined::Undefined => Patch::Keep,
        MaybeUndefined::Null => Patch::Clear,
        MaybeUndefined::Value(blocks) if blocks.is_empty() => Patch::Clear,
        MaybeUndefined::Value(blocks) => Patch::Set(blocks.into_iter().map(content).collect()),
    };
    let error = match update.error {
        MaybeUndefined::Undefined => Patch::Keep,
        MaybeUndefined::Null => Patch::Clear,
        MaybeUndefined::Value(error) => Patch::Set(error),
    };
    Ok(CompactionForm {
        compaction: update.compaction_id.0.to_string(),
        status: compaction_status(update.status),
        summary,
        error,
        facts,
    })
}

/// A compaction's status; one v1 adds later than 1.22.0 is kept by its
/// name too.
#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "foreign enum: CompactionStatus, which is non_exhaustive"
)]
fn compaction_status(status: acp::CompactionStatus) -> CompactionStatus {
    match status {
        acp::CompactionStatus::InProgress => CompactionStatus::InProgress,
        acp::CompactionStatus::Completed => CompactionStatus::Completed,
        acp::CompactionStatus::Failed => CompactionStatus::Failed,
        acp::CompactionStatus::Cancelled => CompactionStatus::Cancelled,
        acp::CompactionStatus::Other(name) => CompactionStatus::Other { name },
        other => CompactionStatus::Other {
            name: serde_json::to_value(&other)
                .ok()
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_default(),
        },
    }
}

/// `compaction_summary_chunk`: one block of a compaction's summary.
fn compaction_chunk(update: Value) -> Result<Update, BadParams> {
    let chunk: acp::CompactionSummaryChunk =
        serde_json::from_value(update).map_err(|e| BadParams::from_serde(&e))?;
    Ok(Update::CompactionChunk {
        compaction: chunk.compaction_id.0.to_string(),
        content: content(chunk.content),
    })
}

/// `notice { severity, title, description? }` (ACP's session notices RFD),
/// read by hand, as `prompt_suggestions_update` is. A severity Brindle
/// doesn't know is information, as the RFD asks for a plain presentation. A
/// title or description that isn't text is none, and with neither the
/// notice says nothing: `None`.
fn notice(update: &Value) -> Option<AgentNotice> {
    let text = |key: &str| {
        update.get(key).and_then(Value::as_str).filter(|text| !text.trim().is_empty()).map(str::to_owned)
    };
    let level = match update.get("severity").and_then(Value::as_str) {
        Some("warning") => NoticeLevel::Warning,
        Some("error") => NoticeLevel::Error,
        Some(_) | None => NoticeLevel::Info,
    };
    let (title, description) = (text("title"), text("description"));
    if title.is_none() && description.is_none() {
        return None;
    }
    Some(AgentNotice { level, title: title.unwrap_or_default(), description })
}

/// ACP's `prompt_suggestions_update`, read by hand (the schema crate's type
/// is behind `unstable_prompt_suggestions`, which stays off;
/// `agents-air-extensions` decision 8): `{suggestions: [{prompt:
/// [ContentBlock]}]}`, the first suggestion whose text blocks, joined,
/// aren't blank, other blocks skipped, cut at `MAX_SUGGESTION`.
/// `Some(None)` clears (an empty list, or only blank ones); any other shape
/// is `None`, an update Brindle can't read, never a failure.
fn standard_suggestion(update: &Value) -> Option<Option<String>> {
    let suggestions = update.get("suggestions")?.as_array()?;
    let mut texts = Vec::with_capacity(suggestions.len());
    for suggestion in suggestions {
        let blocks = suggestion.get("prompt")?.as_array()?;
        let text: String = blocks
            .iter()
            .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|block| block.get("text").and_then(Value::as_str))
            .collect();
        texts.push(text);
    }
    Some(air::first_suggestion(texts.iter().map(String::as_str)))
}

/// v1's `plan` (OpenSpec change `agents-plans`, decision 2): the unnamed
/// plan, whose id is empty, its entries read one by one; with none, its
/// removal. Without an `entries` list the update is malformed.
fn unnamed_plan(update: &Value) -> Result<PlanChange, BadParams> {
    let entries = update
        .get("entries")
        .and_then(Value::as_array)
        .ok_or_else(|| BadParams::missing("entries"))?;
    if entries.is_empty() {
        return Ok(PlanChange::Removed { id: String::new() });
    }
    let (items, unreadable) = plan_entries(entries);
    Ok(PlanChange::Set {
        plan: Plan {
            id: String::new(),
            body: PlanBody::Items { items, omitted: 0 },
        },
        unreadable,
    })
}

/// `plan_update` (the `plan` client capability): a named checklist or
/// Markdown text, whole. One without a plan id, or of a type Brindle
/// doesn't know, is [`PlanChange::Unreadable`], saying what it lacked.
fn plan_update(update: &Value) -> PlanChange {
    let unreadable = |what: &str| PlanChange::Unreadable { what: what.into() };
    let Some(plan) = update.get("plan").filter(|plan| plan.is_object()) else {
        return unreadable("it has no plan");
    };
    let Some(id) = plan_id(plan) else {
        return unreadable("it has no plan id");
    };
    match plan.get("type").and_then(Value::as_str) {
        Some("items") => match plan.get("entries").and_then(Value::as_array) {
            Some(entries) => {
                let (items, unreadable) = plan_entries(entries);
                PlanChange::Set {
                    plan: Plan {
                        id,
                        body: PlanBody::Items { items, omitted: 0 },
                    },
                    unreadable,
                }
            }
            None => unreadable("it has no entries"),
        },
        // AIR's appended text (`agents-air-codex`, decision 6), on the
        // update beside the plan: the plan's own empty `content` is never
        // read as the plan emptied.
        Some("markdown") => match update.get("_meta").map_or(AirRecord::Absent, air::plan_delta) {
            AirRecord::Read(text) => PlanChange::Append { id, text },
            AirRecord::Unread { .. } => unreadable("its appended text"),
            AirRecord::Absent => markdown_plan(plan, id),
        },
        Some(other) => PlanChange::Unreadable {
            what: format!("its type {other:?}"),
        },
        None => unreadable("it has no type"),
    }
}

/// A Markdown plan sent whole.
fn markdown_plan(plan: &Value, id: String) -> PlanChange {
    match plan.get("content").and_then(Value::as_str) {
        Some(text) => PlanChange::Set {
            plan: Plan {
                id,
                body: PlanBody::Markdown {
                    text: text.to_owned(),
                    path: plan.get("path").and_then(Value::as_str).map(str::to_owned),
                    cut: false,
                },
            },
            unreadable: 0,
        },
        None => PlanChange::Unreadable {
            what: "it has no text".into(),
        },
    }
}

/// `plan_removed`: the plan with its `planId` is gone.
fn plan_removed(update: &Value) -> PlanChange {
    match plan_id(update) {
        Some(id) => PlanChange::Removed { id },
        None => PlanChange::Unreadable {
            what: "it has no plan id".into(),
        },
    }
}

/// An object's `planId`, when it is a string that isn't empty.
fn plan_id(object: &Value) -> Option<String> {
    object
        .get("planId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

/// A plan's entries, read one by one: each needs its `content`, `status`
/// and `priority` as strings, a status or priority v1 doesn't name kept
/// by its name. The count is of those that couldn't be read.
fn plan_entries(entries: &[Value]) -> (Vec<PlanItem>, usize) {
    let mut items = Vec::new();
    let mut unreadable = 0;
    for entry in entries {
        let text = |key: &str| entry.get(key).and_then(Value::as_str);
        match (text("content"), text("status"), text("priority")) {
            (Some(content), Some(status), Some(priority)) => items.push(PlanItem {
                text: content.to_owned(),
                status: match status {
                    "pending" => ItemStatus::Pending,
                    "in_progress" => ItemStatus::InProgress,
                    "completed" => ItemStatus::Completed,
                    "cancelled" => ItemStatus::Cancelled,
                    other => ItemStatus::Other { name: other.to_owned() },
                },
                priority: match priority {
                    "high" => Priority::High,
                    "medium" => Priority::Medium,
                    "low" => Priority::Low,
                    other => Priority::Other { name: other.to_owned() },
                },
            }),
            (None, _, _) | (_, None, _) | (_, _, None) => unreadable += 1,
        }
    }
    (items, unreadable)
}

/// A `session_info_update`, read by hand (`agents-session-info` decision
/// 14): its `title` and `updatedAt` each kept by no key, cleared by `null`
/// and set by a string, and every other key, `_meta` included, kept as sent
/// in `rest`. A `title` or `updatedAt` of another JSON type is kept in
/// `rest` too, so one odd field never costs the update (`railway R5`) and
/// nothing the agent said is lost.
fn session_info(update: Value) -> InfoUpdate {
    let mut rest = match update {
        Value::Object(map) => map,
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Map::new()
        }
    };
    rest.remove("sessionUpdate");
    let title = text_patch(&mut rest, "title");
    let updated_at = text_patch(&mut rest, "updatedAt");
    // Codex's thread status (`agents-form-elicitation`, decision 14), read
    // and kept with the rest as sent.
    let activity = rest
        .get("_meta")
        .and_then(|meta| meta.get("codex"))
        .and_then(|codex| codex.get("threadStatus"))
        .and_then(|status| status.get("type"))
        .and_then(Value::as_str)
        .map(|status| if status == "active" { Activity::Active } else { Activity::Inactive });
    // AIR's records (OpenSpec change `agents-air-extensions`, decisions 7,
    // 8, 10 and 12): read, then taken out of what is kept.
    // And the goal (`agents-air-background-work`, decision 12).
    let (failure, replay_end, suggestion, goal) = match rest.get_mut("_meta") {
        Some(meta) => {
            let read = (
                air::session_failure(meta),
                air::load_replay_end(meta),
                air::prompt_suggestion(meta),
                air::goal_snapshot(meta),
            );
            if take_read_keys(meta) {
                rest.remove("_meta");
            }
            read
        }
        None => (AirRecord::Absent, AirRecord::Absent, AirRecord::Absent, AirRecord::Absent),
    };
    InfoUpdate {
        title,
        updated_at,
        rest,
        failure,
        replay_end,
        suggestion,
        activity,
        goal,
    }
}

/// Takes the keys the reducer reads out of a session info update's
/// `_meta`: the predicted prompt, and the failure record and replay end in
/// the AIR namespace. What is left is kept as sent (decision 12), but for
/// what taking them emptied; true when that is all of `_meta`.
fn take_read_keys(meta: &mut Value) -> bool {
    let Some(meta) = meta.as_object_mut() else {
        return false;
    };
    let mut took = meta.remove("promptSuggestions").is_some();
    if let Some(Value::Object(jetbrains)) = meta.get_mut("jetbrains") {
        if let Some(Value::Object(namespace)) = jetbrains.get_mut("air") {
            took |= namespace.remove("sessionFailure").is_some();
            took |= namespace.remove("loadReplayEnd").is_some();
            took |= namespace.remove("goal").is_some();
            // What taking them left empty goes too (decision 12): an AIR
            // namespace holding only its version, then an empty
            // `jetbrains`.
            if took && namespace.keys().all(|key| key == "version") {
                jetbrains.remove("air");
            }
        }
        if took && jetbrains.is_empty() {
            meta.remove("jetbrains");
        }
    }
    took && meta.is_empty()
}

/// ACP's "undefined, null or a string" field `key`, taken out of `rest`
/// unless it is another JSON type, which stays there (and keeps the field).
fn text_patch(rest: &mut Map<String, Value>, key: &str) -> Patch<String> {
    match rest.get(key) {
        None => Patch::Keep,
        Some(Value::Null) => {
            rest.remove(key);
            Patch::Clear
        }
        Some(Value::String(_)) => match rest.remove(key) {
            Some(Value::String(text)) => Patch::Set(text),
            Some(_) | None => Patch::Keep,
        },
        Some(Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_)) => Patch::Keep,
    }
}

fn chunk(update: Value) -> Result<Content, BadParams> {
    let chunk: acp::ContentChunk =
        serde_json::from_value(update).map_err(|e| BadParams::from_serde(&e))?;
    Ok(content(chunk.content))
}

#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "foreign enum: ContentBlock, which is non_exhaustive"
)]
fn content(block: acp::ContentBlock) -> Content {
    match block {
        acp::ContentBlock::Text(text) => Content::Text(text.text),
        acp::ContentBlock::Image(_) => Content::Other(ContentKind::Image),
        acp::ContentBlock::Audio(_) => Content::Other(ContentKind::Audio),
        acp::ContentBlock::ResourceLink(link) => {
            let field = |text: &str| cut_to(&clean(text), MAX_CITATION_TEXT);
            let optional = |text: Option<String>| text.map(|text| field(&text)).filter(|text| !text.is_empty());
            let uri = cut_to(&clean(&link.uri), MAX_CITATION_URI);
            if uri.trim().is_empty() {
                Content::Other(ContentKind::ResourceLink)
            } else {
                Content::Link {
                    uri,
                    name: field(&link.name),
                    title: optional(link.title),
                    description: optional(link.description),
                }
            }
        }
        acp::ContentBlock::Resource(_) => Content::Other(ContentKind::Resource),
        _ => Content::Other(ContentKind::Unknown),
    }
}

/// The fields of a tool call read by hand (design decision 3): taken out
/// before the crate decodes the rest, so one bad item never costs the
/// update.
const BY_HAND: [&str; 6] = ["content", "locations", "rawInput", "rawOutput", "_meta", "name"];

/// The update without [`BY_HAND`]'s fields, and those fields.
fn split(mut rest: Value) -> (Value, Map<String, Value>) {
    let mut taken = Map::new();
    if let Some(object) = rest.as_object_mut() {
        for key in BY_HAND {
            if let Some(value) = object.remove(key) {
                taken.insert(key.to_owned(), value);
            }
        }
    }
    (rest, taken)
}

/// Whether `call` has a field that isn't known, or one that is dropped as it is
/// read ([`ToolDetail::odd`]).
fn is_odd(call: &Value) -> bool {
    !call.as_object().is_some_and(mcp::call_whole)
}

/// The agent's own tool that `call` names. One in doubt is odd.
fn own_tool(call: &Value) -> Option<OwnTool> {
    call.as_object().and_then(|call| mcp::own_tool(call).ok().flatten())
}

fn tool_call(update: Value) -> Result<ToolCall, BadParams> {
    let (mcp, odd, tool) = (mcp::ways(&update), is_odd(&update), own_tool(&update));
    let (rest, taken) = split(update);
    let call: acp::ToolCall =
        serde_json::from_value(rest).map_err(|e| BadParams::from_serde(&e))?;
    let mut detail = ToolDetail { mcp, odd, tool, ..tool_detail(taken) };
    // A new call with no content has none.
    if detail.content == Patch::Keep {
        detail.content = Patch::Set(Vec::new());
    }
    Ok(ToolCall {
        call: call.tool_call_id.0.to_string(),
        title: call.title,
        kind: tool_kind(call.kind),
        status: tool_status(call.status).unwrap_or(ToolStatus::Pending),
        detail,
    })
}

fn tool_change(update: Value) -> Result<ToolChange, BadParams> {
    let (mcp, odd, tool) = (mcp::ways(&update), is_odd(&update), own_tool(&update));
    let (rest, taken) = split(update);
    let update: acp::ToolCallUpdate =
        serde_json::from_value(rest).map_err(|e| BadParams::from_serde(&e))?;
    // v1 can't clear a tool call's field: `null` reads as left out.
    Ok(ToolChange {
        call: update.tool_call_id.0.to_string(),
        title: Patch::kept_or_set(update.fields.title),
        kind: Patch::kept_or_set(update.fields.kind.map(tool_kind)),
        status: Patch::kept_or_set(update.fields.status.and_then(tool_status)),
        detail: ToolDetail { mcp, odd, tool, ..tool_detail(taken) },
    })
}

/// [`BY_HAND`]'s fields, read one at a time. A field that is absent or
/// `null` is kept (v1 can't clear one); `content` or `locations` that isn't
/// a list counts as one unreadable item, as each location that doesn't
/// read does.
fn tool_detail(mut taken: Map<String, Value>) -> ToolDetail {
    let mut detail = ToolDetail::default();
    match taken.remove("content") {
        None | Some(Value::Null) => {}
        Some(Value::Array(items)) => {
            let mut kept = Vec::new();
            for item in items {
                match tool_item(item) {
                    Some(item) => kept.push(item),
                    None => detail.unreadable = detail.unreadable.saturating_add(1),
                }
            }
            detail.content = Patch::Set(kept);
        }
        Some(_) => detail.unreadable = 1,
    }
    match taken.remove("locations") {
        None | Some(Value::Null) => {}
        Some(Value::Array(list)) => {
            let sent = list.len();
            let kept: Vec<Location> = list
                .into_iter()
                .filter_map(|location| {
                    let location: acp::ToolCallLocation = serde_json::from_value(location).ok()?;
                    Some(Location {
                        path: location.path.to_string_lossy().into_owned(),
                        line: location.line,
                    })
                })
                .collect();
            let unread = u32::try_from(sent - kept.len()).unwrap_or(u32::MAX);
            detail.unreadable = detail.unreadable.saturating_add(unread);
            detail.locations = Patch::Set(kept);
        }
        Some(_) => detail.unreadable = detail.unreadable.saturating_add(1),
    }
    let input = taken.remove("rawInput");
    detail.plan_file = input.as_ref().and_then(air::plan_file);
    // `agents-subagent-spawn-line`, decision 6a: an update doesn't say which
    // tool it is of, so every input is read, and the reducer takes a held
    // call's alone.
    detail.message = input.as_ref().map_or(Said::Nothing, air::message);
    detail.command = input.as_ref().map_or(InputCommand::Absent, command);
    detail.directory = input.as_ref().map_or(Patch::Keep, directory);
    detail.steps = update_steps(taken.remove("name").as_ref(), input.as_ref());
    detail.input = raw(input);
    detail.result = raw(taken.remove("rawOutput"));
    if let Some(meta) = taken.get("_meta") {
        detail.outputs = terminal_meta(meta);
        // An unread hint is left out, as an absent one: the call keeps
        // its own (`agents-air-extensions`, decisions 3 and 9).
        detail.hint = air::tool_hint(meta).read();
        // `agents-air-background-work`, decisions 4 and 7.
        detail.backgrounded = air::backgrounded(meta).read().unwrap_or(false);
        detail.parent = air::parent_tool_use(meta);
        detail.sends_message = air::sends_message(meta);
    }
    detail
}

/// The names agents give a command's text in `rawInput`: `command` is
/// Codex's, Claude's and Copilot's, `CommandLine` Antigravity's (the
/// captures of every agent's permission requests).
const COMMAND_KEYS: [&str; 2] = ["command", "CommandLine"];

/// The names that say a field is a command, in lower case without `_` or
/// `-`: [`COMMAND_KEYS`], which are read, and others no captured agent
/// uses, which only say that one is there.
const COMMAND_LIKE: [&str; 6] = ["command", "commandline", "cmd", "argv", "script", "shellcommand"];

/// What a `rawInput` says it runs (OpenSpec change
/// `agents-permission-command`, decision 1): the string under one of
/// [`COMMAND_KEYS`], when it isn't blank and no other field is like a
/// command, with its `cwd`. A list of arguments isn't read: joining it
/// would make up its quoting. Copilot's `commands` lists the programs its
/// `command` runs, so it counts only alone.
fn command(input: &Value) -> InputCommand {
    let fields = match input {
        Value::Null => return InputCommand::Absent,
        Value::Object(fields) => fields,
        Value::String(_) | Value::Array(_) | Value::Bool(_) | Value::Number(_) => return InputCommand::Unnamed,
    };
    let like = |key: &str| {
        let key = key.to_lowercase().replace(['_', '-'], "");
        COMMAND_LIKE.contains(&key.as_str())
    };
    let mut named = fields.iter().filter(|(key, _)| like(key));
    let (key, value) = match (named.next(), named.next()) {
        (Some(field), None) => field,
        (Some(_), Some(_)) => return InputCommand::Unread,
        (None, _) if fields.contains_key("commands") => return InputCommand::Unread,
        (None, _) => return InputCommand::Absent,
    };
    // A little past the reducer's bounds, so it can tell one that was cut
    // and a huge one costs no more (`agents-event-bounds` decision 5).
    let text = |value: &Value, limit: usize| {
        value.as_str().filter(|text| !text.trim().is_empty()).map(|text| within(text, limit + 4).to_owned())
    };
    match text(value, FIELD_LIMIT).filter(|_| COMMAND_KEYS.contains(&key.as_str())) {
        Some(line) => InputCommand::Read(CommandForm {
            text: line,
            cwd: fields.get("cwd").and_then(|cwd| text(cwd, MAX_PATH)),
        }),
        None => InputCommand::Unread,
    }
}

/// The directory a `rawInput` names, a little past the reducer's bound as
/// [`command`]'s texts are; `Clear` for a `cwd` that isn't a text with
/// something in it.
fn directory(input: &Value) -> Patch<String> {
    match input.get("cwd") {
        None | Some(Value::Null) => Patch::Keep,
        Some(Value::String(cwd)) if !cwd.trim().is_empty() => Patch::Set(within(cwd, MAX_PATH + 4).to_owned()),
        Some(_) => Patch::Clear,
    }
}

/// [`command`] of a raw input kept as text ([`raw`] made it from the
/// `rawInput`). One that was a string, or was cut, no longer reads.
pub fn command_in(input: &str) -> InputCommand {
    serde_json::from_str(input).map_or(InputCommand::Unnamed, |input| command(&input))
}

/// Antigravity's `update_steps` (OpenSpec change
/// `agents-antigravity-steps`, decision 1), read by structure: the call's
/// own `name` is `update_steps` and `rawInput.steps` is a list in which
/// every item has a title that is a string with something in it and a
/// status of `pending`, `in_progress` or `done`. The whole list, empty
/// included. Anything else, one odd item too, is `None`, so the call stays
/// an ordinary tool call; the call's title is never read.
fn update_steps(name: Option<&Value>, input: Option<&Value>) -> Option<Vec<PlanItem>> {
    if name?.as_str()? != "update_steps" {
        return None;
    }
    input?
        .get("steps")?
        .as_array()?
        .iter()
        .map(|step| {
            let title = step.get("title")?.as_str().filter(|title| !title.trim().is_empty())?;
            let status = match step.get("status")?.as_str()? {
                "pending" => ItemStatus::Pending,
                "in_progress" => ItemStatus::InProgress,
                "done" => ItemStatus::Completed,
                _ => return None,
            };
            Some(PlanItem { text: title.to_owned(), status, priority: Priority::Medium })
        })
        .collect()
}

/// One content item, through the crate's `ToolCallContent`; an item of a
/// type the crate doesn't know is [`ToolItemForm::Unknown`], and one that
/// doesn't decode is `None`.
#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "foreign enum: ToolCallContent, which is non_exhaustive"
)]
fn tool_item(item: Value) -> Option<ToolItemForm> {
    let kind = item.get("type")?.as_str()?.to_owned();
    if !matches!(kind.as_str(), "content" | "diff" | "terminal") {
        return Some(ToolItemForm::Unknown { kind });
    }
    // AIR's Git patch (`agents-air-extensions`, decisions 3 and 5): once
    // its key is present, the placeholder texts beside it are never read.
    if kind == "diff"
        && let Some(meta) = item.get("_meta")
    {
        let path = || item.get("path").and_then(Value::as_str).map(str::to_owned);
        match air::diff_patch(meta) {
            AirRecord::Absent => {}
            AirRecord::Read(patch) if patch.len() <= MAX_PATCH => {
                return Some(ToolItemForm::Patched { path: path()?, patch });
            }
            AirRecord::Read(_) | AirRecord::Unread { .. } => {
                return Some(ToolItemForm::Unavailable { path: path()? });
            }
        }
    }
    let item: acp::ToolCallContent = serde_json::from_value(item).ok()?;
    Some(match item {
        acp::ToolCallContent::Content(block) => ToolItemForm::Content(content(block.content)),
        acp::ToolCallContent::Diff(diff) => ToolItemForm::RawDiff {
            path: diff.path.to_string_lossy().into_owned(),
            old: diff.old_text,
            new: diff.new_text,
        },
        acp::ToolCallContent::Terminal(terminal) => ToolItemForm::Terminal {
            terminal: terminal.terminal_id.0.to_string(),
        },
        _ => ToolItemForm::Unknown { kind },
    })
}

/// `rawInput` or `rawOutput` as text: a string as itself, anything else as
/// indented JSON; absent or `null` keeps it. Either is made only up to
/// [`RAW_CAP`] bytes, cut at a character boundary (`agents-event-bounds`
/// decision 5), so a value whose indented form is huge costs no more than
/// its bound; one longer than [`RAW_LIMIT`] comes out longer than it, and
/// the reducer marks it cut.
fn raw(value: Option<Value>) -> Patch<String> {
    match value {
        None | Some(Value::Null) => Patch::Keep,
        Some(Value::String(mut text)) => {
            let kept = within(&text, RAW_CAP).len();
            text.truncate(kept);
            Patch::Set(text)
        }
        Some(value) => Patch::Set(pretty_capped(&value, RAW_CAP).text()),
    }
}

/// The most of a raw value [`raw`] makes: past [`RAW_LIMIT`], so the
/// reducer can tell a value that was cut.
const RAW_CAP: usize = RAW_LIMIT + 4;

/// `text` cut to at most `limit` bytes at a character boundary.
fn within(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let mut cut = limit;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    &text[..cut]
}

/// `value`'s indented JSON written into a [`Capped`] of `limit`: the
/// writer stops serde_json at its first refused write.
fn pretty_capped(value: &Value, limit: usize) -> Capped {
    let mut capped = Capped::new(limit);
    // An error is the cap reached (or a value serde_json can't write),
    // either way what was kept stands.
    let _ = serde_json::to_writer_pretty(&mut capped, value);
    capped
}

/// A writer that keeps at most `limit` bytes and refuses the write that
/// would pass it (`WriteZero`), so its writer stops there.
struct Capped {
    bytes: Vec<u8>,
    limit: usize,
    /// The bytes offered, kept or not.
    offered: usize,
    /// The longest one write offered.
    largest: usize,
}

impl Capped {
    fn new(limit: usize) -> Self {
        Self {
            bytes: Vec::new(),
            limit,
            offered: 0,
            largest: 0,
        }
    }

    /// What was kept, cut back to its last whole UTF-8 character.
    fn text(self) -> String {
        match String::from_utf8(self.bytes) {
            Ok(text) => text,
            Err(error) => {
                let valid = error.utf8_error().valid_up_to();
                let mut bytes = error.into_bytes();
                bytes.truncate(valid);
                String::from_utf8(bytes).unwrap_or_default()
            }
        }
    }
}

impl std::io::Write for Capped {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.offered = self.offered.saturating_add(buf.len());
        self.largest = self.largest.max(buf.len());
        let room = self.limit.saturating_sub(self.bytes.len());
        if buf.len() > room {
            self.bytes.extend_from_slice(&buf[..room]);
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Codex's terminal convention in `_meta` (flag 1; decision 6's As built):
/// `terminal_info`, `terminal_output_delta` and `terminal_exit`, in that
/// order. Each needs a string `terminal_id`; one without is left out.
fn terminal_meta(meta: &Value) -> Vec<OutputForm> {
    let mut outputs = Vec::new();
    let field = |key: &str| meta.get(key).filter(|value| value.is_object());
    let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
    if let Some(info) = field("terminal_info")
        && let Some(terminal) = text(info, "terminal_id")
    {
        outputs.push(OutputForm::Opened {
            terminal,
            cwd: text(info, "cwd"),
            command: text(info, "command"),
        });
    }
    if let Some(delta) = field("terminal_output_delta")
        && let Some(terminal) = text(delta, "terminal_id")
        && let Some(data) = text(delta, "data")
    {
        outputs.push(OutputForm::Appended {
            terminal,
            bytes: data.into_bytes(),
        });
    }
    if let Some(exit) = field("terminal_exit")
        && let Some(terminal) = text(exit, "terminal_id")
    {
        let code = exit
            .get("exit_code")
            .and_then(Value::as_i64)
            .and_then(|code| i32::try_from(code).ok());
        let exit = match (code, text(exit, "signal")) {
            (Some(code), _) => Some(Exit::Code { code }),
            (None, Some(name)) => Some(Exit::Signal { name }),
            (None, None) => None,
        };
        outputs.push(OutputForm::Exited { terminal, exit });
    }
    outputs
}

#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "foreign enum: ToolKind, which is non_exhaustive"
)]
fn tool_kind(kind: acp::ToolKind) -> ToolKind {
    match kind {
        acp::ToolKind::Read => ToolKind::Read,
        acp::ToolKind::Edit => ToolKind::Edit,
        acp::ToolKind::Delete => ToolKind::Delete,
        acp::ToolKind::Move => ToolKind::Move,
        acp::ToolKind::Search => ToolKind::Search,
        acp::ToolKind::Execute => ToolKind::Execute,
        acp::ToolKind::Think => ToolKind::Think,
        acp::ToolKind::Fetch => ToolKind::Fetch,
        acp::ToolKind::SwitchMode => ToolKind::SwitchMode,
        _ => ToolKind::Other,
    }
}

/// `None` for a status the crate added after 1.22.0: the field is left as
/// it was, as the crate does with a status it can't read.
#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "foreign enum: ToolCallStatus, which is non_exhaustive"
)]
fn tool_status(status: acp::ToolCallStatus) -> Option<ToolStatus> {
    match status {
        acp::ToolCallStatus::Pending => Some(ToolStatus::Pending),
        acp::ToolCallStatus::InProgress => Some(ToolStatus::InProgress),
        acp::ToolCallStatus::Completed => Some(ToolStatus::Completed),
        acp::ToolCallStatus::Failed => Some(ToolStatus::Failed),
        _ => None,
    }
}

/// Whether a session update's `params` tell of a tool call, or change one.
pub fn tells_of_a_call(params: &Value) -> bool {
    params.pointer("/update/toolCallId").is_some()
}

/// Whether `line`, which isn't a message, has a name in it that every message
/// has, or every one that tells of a call. A warning or a debug print has none.
pub fn may_be_a_message(line: &[u8]) -> bool {
    [r#""jsonrpc""#, r#""toolCallId""#, r#""sessionUpdate""#]
        .iter()
        .any(|name| line.windows(name.len()).any(|part| part == name.as_bytes()))
}

/// What a session update's `params` say of tool calls, by its kind.
pub fn told_of_calls(params: &Value) -> ToldOfCalls {
    let update = params.get("update");
    match update.and_then(|update| update.get("sessionUpdate")).and_then(Value::as_str) {
        Some("tool_call" | "tool_call_update") => {
            let id = update.and_then(|update| update.get("toolCallId")).and_then(Value::as_str);
            ToldOfCalls::Reads(id.map(str::to_owned).into_iter().collect())
        }
        // The only kinds that a capture shows beside a call: a task that it
        // started, and a place in the conversation. They say nothing of what
        // the call does.
        Some("async_task_spawned" | "async_task_progress" | "async_task_state_update" | "cursor_update") => ToldOfCalls::Nothing,
        Some(_) | None => calls_named(params).map_or(ToldOfCalls::Nothing, ToldOfCalls::Unread),
    }
}

/// The ids of the tool calls that `said` names at any depth, in a field whose
/// name starts with `toolCall`: `None` when it has no such field, and empty when
/// no text in one is an id.
pub fn calls_named(said: &Value) -> Option<Vec<String>> {
    let mut named = None;
    look_for_calls(said, false, &mut named);
    named
}

fn has_a_text(value: &Value) -> bool {
    match value {
        Value::String(_) => true,
        Value::Array(items) => items.iter().any(has_a_text),
        Value::Object(fields) => fields.values().any(has_a_text),
        Value::Null | Value::Bool(_) | Value::Number(_) => false,
    }
}

fn look_for_calls(said: &Value, is_id: bool, named: &mut Option<Vec<String>>) {
    match said {
        Value::Object(fields) => {
            for (name, value) in fields {
                // A count of calls, or an empty list of them, names none. An id
                // that is no text is one that can't be read.
                let names = name.starts_with("toolCall") && (has_a_text(value) || (name == "toolCallId" && !value.is_null()));
                if names {
                    named.get_or_insert_default();
                }
                // `{"toolCalls": [{"id": …}]}` too.
                look_for_calls(value, names || (is_id && name == "id"), named);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| look_for_calls(item, is_id, named)),
        Value::String(id) if is_id => named.get_or_insert_default().push(id.clone()),
        Value::String(_) | Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// Decodes a permission request by hand, so an option kind Brindle doesn't
/// know doesn't lose the request (the crate rejects it whole). An option
/// missing its id, name or kind is left out; `options` that isn't a list
/// fails the decode. A `toolCall` that doesn't read is kept as it was sent,
/// for the person to see.
pub fn permission_request(mut params: Value) -> Result<PermissionRequest, BadParams> {
    let session_id = params
        .get("sessionId")
        .and_then(Value::as_str)
        .ok_or_else(|| BadParams::missing("sessionId"))?
        .to_owned();
    let options = params
        .get("options")
        .and_then(Value::as_array)
        .ok_or_else(|| BadParams::missing("options"))?
        .iter()
        .filter_map(requested_option)
        .collect();
    // The request's own `_meta`, not its tool call's (`agents-air-extensions`
    // decision 6; the captures of task 1.1).
    let presentation = params.get("_meta").map_or(AirRecord::Absent, air::permission);
    // Before the call is taken out of the request.
    let bare = mcp::bare(&params);
    let whole = mcp::whole(&params);
    let raw_input = params.pointer("/toolCall/rawInput").filter(|input| !input.is_null()).cloned();
    let call = match params.get_mut("toolCall").map(Value::take) {
        None | Some(Value::Null) => RequestedCall::Absent,
        Some(call) => {
            // Bounded, so it costs little for the calls that do read.
            let sent = pretty_capped(&call, RAW_CAP).text();
            tool_change(call).map_or(RequestedCall::Unread(sent), |change| RequestedCall::Read(Box::new(change)))
        }
    };
    Ok(PermissionRequest {
        session_id,
        call,
        options,
        presentation,
        bare,
        raw_input,
        whole,
    })
}

fn requested_option(option: &Value) -> Option<RequestedOption> {
    let text = |key: &str| option.get(key).and_then(Value::as_str).map(str::to_owned);
    let kind = text("kind")?;
    Some(RequestedOption {
        id: text("optionId")?,
        name: text("name")?,
        kind: match kind.as_str() {
            "allow_once" => OptionKind::Known(PermissionKind::AllowOnce),
            "allow_always" => OptionKind::Known(PermissionKind::AllowAlways),
            "reject_once" => OptionKind::Known(PermissionKind::RejectOnce),
            "reject_always" => OptionKind::Known(PermissionKind::RejectAlways),
            _ => OptionKind::Unknown { name: kind },
        },
    })
}

/// The id a `$/cancel_request` withdraws.
pub fn cancel_request(params: &Value) -> Result<Id, BadParams> {
    params
        .get("requestId")
        .and_then(Id::parse)
        .ok_or_else(|| BadParams::missing("requestId"))
}

/// That `session/resume` or `session/load` succeeded, as `how` says: its
/// result has nothing the reducer reads, but must be an object the schema
/// crate accepts. A load's replay came before it, as `session/update`
/// notifications.
pub fn continued_result(how: Continued, result: Value) -> Result<Offered, BadParams> {
    let offered = start_options(&result);
    match how {
        Continued::Resume => resume_result(result)?,
        Continued::Load => load_result(result)?,
    }
    Ok(offered)
}

/// The options a start's answer (`session/new`, `session/resume`,
/// `session/load`) offers (OpenSpec change `agents-commands`, decisions 3
/// and 12): its `configOptions`, item by item; then, when none of them has
/// category `mode`, one option made from `modes`, and when none has
/// category `model`, one made from the unstable `models` list. A `modes` or
/// `models` that can't be read is left out and not counted: an agent that
/// sends one has done nothing wrong by ACP.
pub fn start_options(result: &Value) -> Offered {
    let mut offered = config_options(result.get("configOptions"));
    let has = |offered: &Offered, category: &OptionCategory| {
        offered.options.iter().any(|held| held.option.category == *category)
    };
    if !has(&offered, &OptionCategory::Mode)
        && let Some((current, choices)) =
            result.get("modes").and_then(|modes| listed(modes, "currentModeId", "availableModes", "id"))
    {
        let id = free_id(&offered.options, "mode");
        let mut option = made(id, "Mode", OptionCategory::Mode, current, choices, OptionKey::Modes);
        option.option.recommended = result.get("modes").and_then(recommendation);
        offered.options.push(option);
    }
    if !has(&offered, &OptionCategory::Model)
        && let Some((current, choices)) = result
            .get("models")
            .and_then(|models| listed(models, "currentModelId", "availableModels", "modelId"))
    {
        let id = free_id(&offered.options, "model");
        let mut option = made(id, "Model", OptionCategory::Model, current, choices, OptionKey::Models);
        option.option.recommended = result.get("models").and_then(recommendation);
        offered.options.push(option);
    }
    offered
}

/// The answer to a set of the option `key` names: a config option's
/// (`session/set_config_option`) carries the whole list of config options;
/// `session/set_mode`'s and `session/set_model`'s are empty by design.
pub fn set_option_result(key: &OptionKey, result: &Value) -> Result<Option<Offered>, BadParams> {
    match key {
        OptionKey::Config { .. } => match result.get("configOptions") {
            Some(Value::Array(_)) => Ok(Some(config_options(result.get("configOptions")))),
            Some(_) | None => Err(BadParams::missing("configOptions")),
        },
        OptionKey::Modes | OptionKey::Models => Ok(None),
    }
}

/// The answer to `session/set_title` (OpenSpec change
/// `agents-session-info`, decision 8), read by hand since the crate
/// defines it only behind a feature: the title the agent stored when its
/// `title` is a string, else `None` (the sent one stands). An object or
/// `null`, as the resume and load answers are; anything else is malformed.
/// `session/fork`'s answer: the new conversation's `sessionId`, read by
/// hand, since the schema crate's fork is behind `unstable_session_fork`
/// (OpenSpec change `agents-air-session-management`, decision 5). Its
/// modes, models and options aren't read.
pub fn fork_result(result: &Value) -> Result<String, BadParams> {
    result
        .get("sessionId")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| BadParams::missing("sessionId"))
}

/// `_session/async_task/stop`'s answer `{stopped}` (OpenSpec change
/// `agents-air-background-work`, decision 8).
pub fn stop_task_result(result: &Value) -> Result<StopAnswer, BadParams> {
    match result.get("stopped") {
        Some(Value::Bool(true)) => Ok(StopAnswer::Stopped),
        Some(Value::Bool(false)) => Ok(StopAnswer::NotStopped),
        Some(_) | None => Err(BadParams::missing("stopped")),
    }
}

/// `_session/steering`'s answer `{outcome, reason?}` (OpenSpec change
/// `agents-prompt-ghost-text-send-now`, decision 4). An outcome Brindle
/// doesn't know is an error, as a missing one is: the agent may have taken
/// the message or not. The reason is only why no turn could take it.
pub fn steering_result(result: &Value) -> Result<Steered, BadParams> {
    match result.get("outcome").and_then(Value::as_str) {
        Some("injected") => Ok(Steered::Injected),
        Some("promptRequired") => Ok(Steered::PromptRequired),
        Some(_) | None => Err(BadParams::missing("outcome")),
    }
}

/// `_session/goal`'s answer: `{}` as both adapters send it; any object
/// (or `null`) is done, as the snapshot that follows says what changed
/// (decision 12).
pub fn goal_result(result: &Value) -> Result<(), BadParams> {
    match result {
        Value::Object(_) | Value::Null => Ok(()),
        Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Err(BadParams::missing("an answer object"))
        }
    }
}

pub fn set_title_result(result: &Value) -> Result<Option<String>, BadParams> {
    match result {
        Value::Object(answer) => Ok(answer.get("title").and_then(Value::as_str).map(str::to_owned)),
        Value::Null => Ok(None),
        Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Err(BadParams::missing("an answer object"))
        }
    }
}

/// The options after a whole list of config options (`config_option_update`
/// or a set's answer) replaces the ones `held` had: the options made from
/// `modes` and `models` stay, unless the new list now has an option of
/// their category, and each keeps its id unless a config option took it.
pub fn merge_options(held: &[OfferedOption], mut update: Offered) -> Offered {
    for kept in held {
        let category = match kept.key {
            OptionKey::Config { .. } => continue,
            OptionKey::Modes => OptionCategory::Mode,
            OptionKey::Models => OptionCategory::Model,
        };
        if update.options.iter().any(|offered| offered.option.category == category) {
            continue;
        }
        let mut kept = kept.clone();
        kept.option.id = free_id(&update.options, &kept.option.id);
        update.options.push(kept);
    }
    update
}

/// A list of config options, item by item: `select` (flat or grouped) and
/// `boolean` are read, an item of another `type` is left out, and one that
/// can't be read is counted. No list, or `null`, is none; one that isn't a
/// list counts as one unreadable.
fn config_options(list: Option<&Value>) -> Offered {
    let mut offered = Offered::default();
    let items = match list {
        None | Some(Value::Null) => return offered,
        Some(Value::Array(items)) => items,
        Some(_) => {
            offered.unreadable = 1;
            return offered;
        }
    };
    for item in items {
        match config_option(item) {
            Read::Option(option) => offered.options.push(*option),
            Read::Other => {}
            Read::Unreadable => offered.unreadable += 1,
        }
    }
    offered
}

/// What one config option read as.
enum Read {
    Option(Box<OfferedOption>),
    /// A `type` Brindle doesn't show, left out without a word.
    Other,
    Unreadable,
}

fn config_option(item: &Value) -> Read {
    let text = |key: &str| item.get(key).and_then(Value::as_str).map(str::to_owned);
    let (Some(id), Some(name)) = (text("id"), text("name")) else {
        return Read::Unreadable;
    };
    let Ok(description) = optional_text(item, "description") else {
        return Read::Unreadable;
    };
    let category = match item.get("category") {
        None | Some(Value::Null) => OptionCategory::Other {
            name: String::new(),
        },
        Some(Value::String(category)) => match category.as_str() {
            "mode" => OptionCategory::Mode,
            "model" => OptionCategory::Model,
            "model_config" => OptionCategory::ModelConfig,
            "thought_level" => OptionCategory::ThoughtLevel,
            other => OptionCategory::Other {
                name: other.to_owned(),
            },
        },
        Some(_) => return Read::Unreadable,
    };
    let kind = match item.get("type").and_then(Value::as_str) {
        Some("select") => {
            let (Some(current), Some(Value::Array(listed))) = (text("currentValue"), item.get("options"))
            else {
                return Read::Unreadable;
            };
            OptionControl::Select {
                current,
                choices: select_choices(listed),
            }
        }
        Some("boolean") => match item.get("currentValue") {
            Some(Value::Bool(on)) => OptionControl::Toggle { on: *on },
            Some(_) | None => return Read::Unreadable,
        },
        Some(_) => return Read::Other,
        None => return Read::Unreadable,
    };
    Read::Option(Box::new(OfferedOption {
        key: OptionKey::Config { id: id.clone() },
        option: SessionOption {
            id,
            name,
            description,
            category,
            kind,
            default: None,
            // The reducer keeps it only when it names one of the choices.
            recommended: recommendation(item),
        },
    }))
}

/// AIR's `recommendedValue` in `item`'s `_meta` (`agents-air-extensions`,
/// decision 4); unread is none.
fn recommendation(item: &Value) -> Option<String> {
    item.get("_meta").and_then(|meta| air::recommended_value(meta).read())
}

/// A select's choices, flat (`[{value, name, description?}]`) or grouped
/// (`[{group, name, options: [...]}]`, each choice naming its group's
/// name), in order; a choice that can't be read is left out, the option
/// kept.
fn select_choices(listed: &[Value]) -> Vec<OptionChoice> {
    let mut choices = Vec::new();
    for item in listed {
        if item.get("group").is_some()
            && let Some(Value::Array(grouped)) = item.get("options")
        {
            let group = item.get("name").and_then(Value::as_str);
            choices.extend(
                grouped
                    .iter()
                    .filter_map(|choice| select_choice(choice, "value", group)),
            );
        } else {
            choices.extend(select_choice(item, "value", None));
        }
    }
    choices
}

fn select_choice(item: &Value, value: &str, group: Option<&str>) -> Option<OptionChoice> {
    let text = |key: &str| item.get(key).and_then(Value::as_str).map(str::to_owned);
    Some(OptionChoice {
        value: text(value)?,
        name: text("name")?,
        description: optional_text(item, "description").ok()?,
        group: group.map(str::to_owned),
        // AIR's model efforts and mode kind (`agents-air-extensions`,
        // decisions 4 and 9); unread is none.
        efforts: item.get("_meta").and_then(|meta| air::reasoning_efforts(meta).read()),
        mode: item.get("_meta").and_then(|meta| air::mode_kind(meta).read()),
    })
}

/// A field that is a string, absent or `null`; any other type is `Err`.
fn optional_text(item: &Value, key: &str) -> Result<Option<String>, ()> {
    match item.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(()),
    }
}

/// v1's `modes` (`{currentModeId, availableModes: [{id, name,
/// description?}]}`) or the unstable `models` (`{currentModelId,
/// availableModels: [{modelId, name, description?}]}`), read by hand as a
/// current value and its choices; `None` for any other shape or an empty
/// list. A choice that can't be read is left out.
fn listed(state: &Value, current: &str, list: &str, value: &str) -> Option<(String, Vec<OptionChoice>)> {
    let current = state.get(current)?.as_str()?.to_owned();
    let choices: Vec<OptionChoice> = state
        .get(list)?
        .as_array()?
        .iter()
        .filter_map(|choice| select_choice(choice, value, None))
        .collect();
    (!choices.is_empty()).then_some((current, choices))
}

/// An option made from `modes` or `models`.
fn made(
    id: String,
    name: &str,
    category: OptionCategory,
    current: String,
    choices: Vec<OptionChoice>,
    key: OptionKey,
) -> OfferedOption {
    OfferedOption {
        option: SessionOption {
            id,
            name: name.to_owned(),
            description: None,
            category,
            kind: OptionControl::Select { current, choices },
            default: None,
            // `start_options` reads the list's own.
            recommended: None,
        },
        key,
    }
}

/// `id`, followed by as many `'` as it takes to be no option's id in
/// `options` (decision 1).
fn free_id(options: &[OfferedOption], id: &str) -> String {
    let mut id = id.to_owned();
    while options.iter().any(|held| held.option.id == id) {
        id.push('\'');
    }
    id
}

/// `available_commands_update`'s `availableCommands` (`[{name,
/// description, input: {hint} | null}]`), item by item: a command without a
/// string `name` and `description` is counted and left out, and an `input`
/// without a string `hint` gives none.
fn commands(update: &Value) -> Result<Update, BadParams> {
    let listed = update
        .get("availableCommands")
        .and_then(Value::as_array)
        .ok_or_else(|| BadParams::missing("availableCommands"))?;
    let mut commands = Vec::new();
    let mut unreadable = 0;
    for item in listed {
        let text = |key: &str| item.get(key).and_then(Value::as_str).map(str::to_owned);
        match (text("name"), text("description")) {
            (Some(name), Some(description)) => commands.push(SlashCommand {
                name,
                description,
                hint: item
                    .get("input")
                    .and_then(|input| input.get("hint"))
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                // AIR's command kind (`agents-air-extensions`, decision 9).
                skill: item.get("_meta").and_then(|meta| air::command_skill(meta).read()),
                // AIR's command action (`agents-air-codex`, decision 5): an
                // option's change, or the start of a prompt
                // (`agents-air-background-work`, decision 12).
                sets: item.get("_meta").and_then(|meta| match air::command_action(meta).read() {
                    Some(CommandAction::SetOption { config, value, reset }) => Some(SetsOption {
                        option: config,
                        value,
                        reset,
                    }),
                    Some(CommandAction::PrefixPrompt) | None => None,
                }),
                prefix: item.get("_meta").is_some_and(|meta| {
                    matches!(air::command_action(meta).read(), Some(CommandAction::PrefixPrompt))
                }),
            }),
            (None, _) | (_, None) => unreadable += 1,
        }
    }
    Ok(Update::Commands {
        commands,
        unreadable,
    })
}

/// `config_option_update`'s whole list.
fn options_update(update: &Value) -> Result<Update, BadParams> {
    match update.get("configOptions") {
        Some(Value::Array(_)) => Ok(Update::Options(config_options(update.get("configOptions")))),
        Some(_) | None => Err(BadParams::missing("configOptions")),
    }
}

/// `current_mode_update`'s mode, for the option made from `modes`.
fn current_mode(update: &Value) -> Result<Update, BadParams> {
    let value = update
        .get("currentModeId")
        .and_then(Value::as_str)
        .ok_or_else(|| BadParams::missing("currentModeId"))?;
    Ok(Update::Current {
        key: OptionKey::Modes,
        value: value.to_owned(),
    })
}

/// A `usage_update`, read by hand (OpenSpec change `agents-session-info`,
/// decisions 2 and 14): `used` and `size` each a JSON integer that fits a
/// `u64`, else the update is malformed; `cost` kept by no key, cleared by
/// `null` and set by `{amount, currency}` (a number and a string, and no
/// other key); every other key, and a `cost` of another shape, kept as
/// sent in `rest`, the model's id there read too ([`model_ran`]).
fn usage(update: Value) -> Result<UsageUpdate, BadParams> {
    let mut rest = match update {
        Value::Object(map) => map,
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Map::new()
        }
    };
    rest.remove("sessionUpdate");
    let tokens = |key: &str| {
        rest.get(key)
            .and_then(Value::as_u64)
            .ok_or_else(|| BadParams::missing(&format!("whole-number {key}")))
    };
    let usage = ContextUsage {
        used: tokens("used")?,
        size: tokens("size")?,
    };
    rest.remove("used");
    rest.remove("size");
    let cost = match rest.get("cost") {
        None => Patch::Keep,
        Some(Value::Null) => {
            rest.remove("cost");
            Patch::Clear
        }
        Some(cost) => match cost_form(cost) {
            Some(cost) => {
                rest.remove("cost");
                Patch::Set(cost)
            }
            None => Patch::Keep,
        },
    };
    let model = model_ran(&rest);
    Ok(UsageUpdate { usage, cost, model, rest })
}

/// The model a `usage_update` says the agent ran, by its full id:
/// claude-agent-acp's `_meta["_claude/model"]`, on every cost it sends
/// (OpenSpec change `agents-billing-plan`, decision 11). The agent's text,
/// so it is taken only when it can name a ledger's row whole: not blank, no
/// control character, and at most [`MAX_TEXT`](crate::usage::MAX_TEXT)
/// bytes. Anything else is no id, and never makes the update malformed.
fn model_ran(update: &Map<String, Value>) -> Option<String> {
    let model = update.get("_meta")?.get("_claude/model")?.as_str()?.trim();
    let kept = !model.is_empty() && model.len() <= crate::usage::MAX_TEXT && !model.chars().any(char::is_control);
    kept.then(|| model.to_owned())
}

/// ACP's `Cost`, `{amount, currency}` with nothing else, else `None`.
fn cost_form(cost: &Value) -> Option<CostForm> {
    let cost = cost.as_object()?;
    let (Some(Value::Number(amount)), Some(Value::String(currency))) =
        (cost.get("amount"), cost.get("currency"))
    else {
        return None;
    };
    (cost.len() == 2).then(|| CostForm {
        amount: amount.clone(),
        currency: currency.clone(),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::HashMap;

    use brindle_transcript::{ChoiceEfforts, MessagePhase, ModeKind, SkillMark, ToolHint};

    use crate::acp::air::Presentation;
    use crate::acp::limits::MAX_SUGGESTION;

    use super::*;
    use crate::acp::envelope::{Malformed, Message, decode};

    fn ok(line: &str) -> Message {
        decode(line.as_bytes()).unwrap_or_else(|e| panic!("{line}: {e:?}"))
    }
    use brindle_remote_protocol::serde_json::json;

    /// `agents-client-terminals` decision 8: the five requests' params as
    /// the schema names them.
    #[test]
    fn terminal_requests_read_their_params() {
        let create = terminal_request(
            TerminalMethod::Create,
            json!({
                "sessionId": "s1",
                "command": "sh",
                "args": ["-c", "echo $GREETING"],
                "env": [{"name": "GREETING", "value": "hi"}, {"name": "A", "value": "1"}],
                "cwd": "/home/u/src",
                "outputByteLimit": 4096,
            }),
        );
        assert_eq!(
            create,
            Ok(TerminalRequest::Create(CreateTerminal {
                command: "sh".into(),
                args: vec!["-c".into(), "echo $GREETING".into()],
                env: vec![("GREETING".into(), "hi".into()), ("A".into(), "1".into())],
                cwd: Some("/home/u/src".into()),
                limit: Some(4096),
            }))
        );
        // Only the command is required; `null` lists read as empty.
        assert_eq!(
            terminal_request(
                TerminalMethod::Create,
                json!({"sessionId": "s1", "command": "ls", "args": null, "env": null}),
            ),
            Ok(TerminalRequest::Create(CreateTerminal {
                command: "ls".into(),
                ..CreateTerminal::default()
            }))
        );
        for (method, form) in [
            (TerminalMethod::Output, TerminalRequest::Output { terminal: "brindle-1".into() }),
            (TerminalMethod::Wait, TerminalRequest::Wait { terminal: "brindle-1".into() }),
            (TerminalMethod::Kill, TerminalRequest::Kill { terminal: "brindle-1".into() }),
            (TerminalMethod::Release, TerminalRequest::Release { terminal: "brindle-1".into() }),
        ] {
            let params = json!({"sessionId": "s1", "terminalId": "brindle-1"});
            assert_eq!(terminal_request(method, params), Ok(form), "{method:?}");
            // A missing or mistyped terminal id is bad params.
            assert!(terminal_request(method, json!({"sessionId": "s1"})).is_err(), "{method:?}");
            assert!(
                terminal_request(method, json!({"sessionId": "s1", "terminalId": 7})).is_err(),
                "{method:?}"
            );
        }
        for bad in [
            json!({"sessionId": "s1"}),
            json!({"sessionId": "s1", "command": 3}),
            json!({"sessionId": "s1", "command": "ls", "args": "x"}),
            json!({"sessionId": "s1", "command": "ls", "env": [{"name": "A"}]}),
            json!({"sessionId": "s1", "command": "ls", "outputByteLimit": -1}),
            json!(null),
        ] {
            assert!(terminal_request(TerminalMethod::Create, bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn methods_map_to_their_kinds() {
        assert_eq!(
            request_kind("session/request_permission"),
            RequestKind::Permission
        );
        for method in ["fs/read_text_file", "terminal/resize", "elicitation/complete", "_x/y"] {
            assert_eq!(request_kind(method), RequestKind::Unoffered, "{method}");
        }
        assert_eq!(request_kind("elicitation/create"), RequestKind::Elicitation);
    }

    // --- elicitation (agents-form-elicitation) ---------------------------

    /// A form request's params around `properties`.
    fn form_params(properties: Value) -> Value {
        json!({"sessionId": "s1", "mode": "form", "message": "Pick", "toolCallId": "call_1",
               "requestedSchema": {"type": "object", "title": "T", "description": "D",
                                   "properties": properties, "required": ["a", "nope"]}})
    }

    fn asked(params: Value) -> AskedForm {
        match elicitation(params) {
            Ok(Elicitation::Form(form)) => form,
            other => panic!("{other:?}"),
        }
    }

    fn known(property: &AskedProperty) -> &KnownProperty {
        match property {
            AskedProperty::Known(known) => known,
            AskedProperty::Unknown { kind } => panic!("unknown {kind}"),
        }
    }

    /// `agents-form-elicitation` decision 15: Codex's `isSecret` marks a
    /// property secret when `true`, and only then.
    #[test]
    fn codexs_secret_mark_reads_on_its_property() {
        let form = asked(json!({"sessionId": "s1", "mode": "form", "message": "m",
            "requestedSchema": {"type": "object", "properties": {
                "a": {"type": "string", "_meta": {"codex": {"isSecret": true}}},
                "b": {"type": "string", "_meta": {"codex": {"isSecret": false}}},
                "c": {"type": "string", "_meta": {"codex": {"isSecret": "yes"}}},
                "d": {"type": "boolean"}}}}));
        let secret: Vec<(&str, bool)> =
            form.properties.iter().map(|(key, property)| (key.as_str(), known(property).secret)).collect();
        assert_eq!(secret, [("a", true), ("b", false), ("c", false), ("d", false)]);
    }

    /// The properties keep the line's order past ten (the schema crate's
    /// map would put `question_10` before `question_2`), and the form keeps
    /// its words, call and `required` list as sent.
    #[test]
    fn a_forms_properties_keep_the_lines_order() {
        let text = format!(
            "{{{}}}",
            (0..12)
                .map(|n| format!(r#""question_{n}":{{"type":"string","title":"Q{n}"}}"#))
                .collect::<Vec<_>>()
                .join(",")
        );
        let properties: Value = serde_json::from_str(&text).unwrap();
        let form = asked(form_params(properties));
        let keys: Vec<&str> = form.properties.iter().map(|(key, _)| key.as_str()).collect();
        let expected: Vec<String> = (0..12).map(|n| format!("question_{n}")).collect();
        assert_eq!(keys, expected.iter().map(String::as_str).collect::<Vec<_>>());
        assert_eq!(keys[10], "question_10");
        assert_eq!(form.session_id, "s1");
        assert_eq!(form.call.as_deref(), Some("call_1"));
        assert_eq!(form.message, "Pick");
        assert_eq!((form.title.as_deref(), form.description.as_deref()), (Some("T"), Some("D")));
        assert_eq!(form.required, ["a", "nope"]);
    }

    /// Each kind reads with its bounds and default; a number's as sent.
    #[test]
    fn each_property_kind_reads_with_its_bounds() {
        let form = asked(form_params(json!({
            "name": {"type": "string", "title": "Name", "description": "Yours", "minLength": 1,
                     "maxLength": 9, "pattern": "^a", "format": "email", "default": "a@b.c"},
            "ratio": {"type": "number", "minimum": 0.5, "maximum": 10, "default": 2.25},
            "workers": {"type": "integer", "minimum": 1, "maximum": 8, "default": 4},
            "tests": {"type": "boolean", "default": true},
            "colour": {"type": "string", "enum": ["red", "blue"], "default": "red"},
            "many": {"type": "array", "minItems": 1, "maxItems": 2, "default": ["x"],
                     "items": {"type": "string", "enum": ["x", "y", "z"]}},
        })));
        let kinds: Vec<&FieldKind> = form.properties.iter().map(|(_, p)| &known(p).kind).collect();
        assert_eq!(known(&form.properties[0].1).title.as_deref(), Some("Name"));
        assert_eq!(known(&form.properties[0].1).description.as_deref(), Some("Yours"));
        assert_eq!(
            kinds[0],
            &FieldKind::Text {
                format: Some(TextFormat::Email),
                min_length: Some(1),
                max_length: Some(9),
                pattern: Some("^a".into()),
                default: Some("a@b.c".into()),
            }
        );
        let number = |text: &str| serde_json::from_str::<serde_json::Number>(text).unwrap();
        assert_eq!(
            kinds[1],
            &FieldKind::Number { minimum: Some(number("0.5")), maximum: Some(number("10")), default: Some(number("2.25")) }
        );
        assert_eq!(kinds[2], &FieldKind::Integer { minimum: Some(1), maximum: Some(8), default: Some(4) });
        assert_eq!(kinds[3], &FieldKind::Boolean { default: Some(true) });
        let plain = |value: &str| Choice { value: value.into(), title: value.into(), description: None, preview: None };
        assert_eq!(
            kinds[4],
            &FieldKind::Single { choices: vec![plain("red"), plain("blue")], default: Some("red".into()), other: None }
        );
        assert_eq!(
            kinds[5],
            &FieldKind::Multi {
                choices: vec![plain("x"), plain("y"), plain("z")],
                min_items: Some(1),
                max_items: Some(2),
                default: vec!["x".into()],
                other: None,
            }
        );
        for format in ["uri", "date", "date-time"] {
            let form = asked(form_params(json!({"a": {"type": "string", "format": format}})));
            assert!(matches!(known(&form.properties[0].1).kind, FieldKind::Text { format: Some(_), .. }), "{format}");
        }
    }

    /// Claude's option previews are read from each option's `_meta`; one
    /// that isn't a string is left out.
    #[test]
    fn an_options_preview_is_its_string() {
        let option = |value: &str, preview: Value| {
            json!({"const": value, "title": value.to_uppercase(), "description": "d",
                   "_meta": {"_claude/askUserQuestionOption": {"preview": preview}}})
        };
        let form = asked(form_params(json!({
            "one": {"type": "string", "oneOf": [option("a", json!("set number")), option("b", json!(3)),
                                                {"const": "c", "title": "C"}]},
            "many": {"type": "array", "items": {"anyOf": [option("x", json!("x = 1")), option("y", json!(null))]}},
        })));
        let previews = |kind: &FieldKind| -> Vec<Option<String>> {
            match kind {
                FieldKind::Single { choices, .. } | FieldKind::Multi { choices, .. } => {
                    choices.iter().map(|choice| choice.preview.clone()).collect()
                }
                FieldKind::Text { .. } | FieldKind::Number { .. } | FieldKind::Integer { .. } | FieldKind::Boolean { .. } => {
                    panic!("{kind:?}")
                }
            }
        };
        assert_eq!(previews(&known(&form.properties[0].1).kind), [Some("set number".into()), None, None]);
        assert_eq!(previews(&known(&form.properties[1].1).kind), [Some("x = 1".into()), None]);
        let FieldKind::Single { choices, .. } = &known(&form.properties[0].1).kind else { panic!() };
        assert_eq!((choices[0].title.as_str(), choices[0].description.as_deref()), ("A", Some("d")));
    }

    /// A type Brindle doesn't show is unknown by its name, as is a string
    /// format ACP v1 doesn't name and an array of anything but strings.
    #[test]
    fn an_unknown_property_type_is_kept_by_its_name() {
        let form = asked(form_params(json!({
            "colour": {"type": "color"},
            "host": {"type": "string", "format": "hostname"},
            "nums": {"type": "array", "items": {"type": "number"}},
            "ok": {"type": "boolean"},
        })));
        let kinds: Vec<&AskedProperty> = form.properties.iter().map(|(_, p)| p).collect();
        assert_eq!(kinds[0], &AskedProperty::Unknown { kind: "color".into() });
        assert_eq!(kinds[1], &AskedProperty::Unknown { kind: "string (hostname)".into() });
        assert_eq!(kinds[2], &AskedProperty::Unknown { kind: "array of number".into() });
        assert!(matches!(kinds[3], AskedProperty::Known(_)));
    }

    /// The custom-answer mark, in both spellings and both shapes, rides on
    /// the property it marks.
    #[test]
    fn a_custom_answer_mark_rides_on_its_property() {
        let claude = json!({"questionId": "question_0", "isCustomAnswer": true});
        let form = asked(form_params(json!({
            "question_0": {"type": "string", "oneOf": [{"const": "a", "title": "A"}],
                           "_meta": {"codex": {"isOther": true, "isSecret": false}}},
            "question_0_custom": {"type": "string", "title": "Other",
                                  "_meta": {"jetbrains": {"air": {"version": 1, "customAnswer": claude}}}},
            "question_0_root": {"type": "string", "_meta": {"_askUserQuestionCustomAnswer": claude}},
            "question_0_note": {"type": "string", "_meta": {"codex": {"questionId": "question_0", "role": "user_note"},
                                "_askUserQuestionCustomAnswer": true, "jetbrains": {"air": {"version": 1, "customAnswer": true}}}},
            "lonely": {"type": "string", "_meta": {"_askUserQuestionCustomAnswer": true}},
        })));
        let custom: Vec<Option<String>> =
            form.properties.iter().map(|(_, p)| known(p).custom.clone().read().map(|c| c.question)).collect();
        let q = Some("question_0".to_owned());
        assert_eq!(custom, [None, q.clone(), q.clone(), q, None]);
        assert!(matches!(known(&form.properties[4].1).custom, AirRecord::Unread { .. }));
    }

    /// Each mode and scope: a form, URL and unknown modes, a request scope
    /// in any mode; and params that don't read.
    #[test]
    fn each_mode_and_scope_reads() {
        assert_eq!(
            elicitation(json!({"sessionId": "s1", "mode": "url", "message": "m", "url": "https://x", "elicitationId": "e"})),
            Ok(Elicitation::Url)
        );
        assert_eq!(
            elicitation(json!({"sessionId": "s1", "mode": "telepathy", "message": "m"})),
            Ok(Elicitation::OtherMode { mode: "telepathy".into() })
        );
        for mode in ["form", "url", "other"] {
            assert_eq!(
                elicitation(json!({"requestId": 4, "mode": mode, "message": "m", "requestedSchema": {"properties": {}}})),
                Ok(Elicitation::RequestScoped),
                "{mode}"
            );
        }
        // A form with no properties, no call and no `required`.
        let form = asked(json!({"sessionId": "s1", "mode": "form", "message": "m", "requestedSchema": {}}));
        assert_eq!((form.call, form.properties.len(), form.required.len()), (None, 0, 0));
        for bad in [
            json!(null),
            json!([]),
            json!({"mode": "form", "message": "m", "requestedSchema": {}}),
            json!({"sessionId": 3, "mode": "form", "message": "m", "requestedSchema": {}}),
            json!({"sessionId": "s1", "message": "m", "requestedSchema": {}}),
            json!({"sessionId": "s1", "mode": 1, "message": "m", "requestedSchema": {}}),
            json!({"sessionId": "s1", "mode": "form", "requestedSchema": {}}),
            json!({"sessionId": "s1", "mode": "form", "message": "m"}),
            json!({"sessionId": "s1", "mode": "form", "message": "m", "requestedSchema": []}),
            json!({"sessionId": "s1", "mode": "form", "message": "m", "requestedSchema": {"properties": []}}),
            json!({"sessionId": "s1", "mode": "form", "message": "m", "requestedSchema": {"required": "a"}}),
            form_params(json!({"a": {"title": "no type"}})),
            form_params(json!({"a": {"type": "string", "minLength": "x"}})),
            form_params(json!({"a": {"type": "array", "items": {"type": "string"}}})),
            form_params(json!({"a": 3})),
        ] {
            assert!(elicitation(bad.clone()).is_err(), "{bad}");
        }
    }

    /// Antigravity's captured question forms (`antigravity-1.6.1-question-
    /// form-*`) read as forms of four known properties in the line's order,
    /// with no `required` and no mark anywhere: a select and its `Other`
    /// text field, and a multi-select and its own. Its "Other" is told only
    /// by its key, which the reducer's rule reads.
    #[test]
    fn antigravitys_captured_question_forms_decode_with_no_mark() {
        let logs = [
            include_str!("../../../tests/fixtures/acp/antigravity-1.6.1-question-form-1.log"),
            include_str!("../../../tests/fixtures/acp/antigravity-1.6.1-question-form-2.log"),
            include_str!("../../../tests/fixtures/acp/antigravity-1.6.1-question-form-3.log"),
        ];
        for (n, log) in logs.iter().enumerate() {
            let params = log
                .lines()
                .filter_map(|line| line.strip_prefix("a>c\t"))
                .filter_map(|json| serde_json::from_str::<Value>(json).ok())
                .find(|line| line["method"] == json!("elicitation/create"))
                .map(|line| line["params"].clone())
                .expect("the capture's form");
            assert!(params["requestedSchema"].get("required").is_none(), "{n}: no `required`");
            assert!(!params.to_string().contains("_meta"), "{n}: no `_meta` anywhere");
            let form = asked(params);
            assert_eq!(form.call.as_deref(), Some("t1"), "{n}");
            let keys: Vec<&str> = form.properties.iter().map(|(key, _)| key.as_str()).collect();
            assert_eq!(keys, ["q1", "q1_other", "q2", "q2_other"], "{n}");
            let [q1, q1_other, q2, q2_other] = [0, 1, 2, 3].map(|at| known(&form.properties[at].1));
            assert!(matches!(&q1.kind, FieldKind::Single { choices, other: None, .. } if choices.len() >= 4 && choices[0].value == "1"), "{n}");
            assert!(matches!(&q2.kind, FieldKind::Multi { choices, other: None, .. } if choices.len() >= 4 && choices[0].value == "1"), "{n}");
            assert_eq!(q1.title.as_deref(), Some("What is your favourite color?"), "{n}");
            assert_eq!(q2.title.as_deref(), Some("What are your favourite animals?"), "{n}");
            for (other, question) in [(q1_other, &q1.title), (q2_other, &q2.title)] {
                assert_eq!(other.title.as_deref(), Some("Other"), "{n}");
                let description = other.description.as_deref().unwrap_or_default();
                assert!(description.ends_with(question.as_deref().unwrap_or_default()), "{n}: {description}");
                assert!(matches!(&other.kind, FieldKind::Text { format: None, min_length: None, max_length: None, pattern: None, default: None }), "{n}");
            }
            for property in &form.properties {
                assert_eq!(known(&property.1).custom, AirRecord::Absent, "{n}: {}", property.0);
                assert!(!known(&property.1).secret, "{n}: {}", property.0);
            }
        }
    }

    /// Every line of the elicitation captures reads, and each form is shown
    /// whole: every property known, each custom field marked for its select,
    /// Claude's naming its tool call.
    #[test]
    fn every_line_of_the_elicitation_captures_decodes() {
        let mut forms = 0;
        for (name, bytes) in ELICITATION_CAPTURES {
            let (_, decoded) = decode_capture(bytes);
            for line in decoded {
                let form = match line {
                    Ok(Decoded::Bad(why)) => panic!("{name}: {why}"),
                    Err(malformed) => panic!("{name}: {malformed:?}"),
                    Ok(Decoded::Elicitation(Elicitation::Form(form))) => form,
                    Ok(Decoded::Elicitation(other)) => panic!("{name}: {other:?}"),
                    Ok(_) => continue,
                };
                forms += 1;
                // Codex's plan-mode form names a call id too, of no tool
                // call the log holds.
                if name.starts_with("claude") || name.ends_with("-plan") {
                    assert!(form.call.is_some(), "{name}");
                } else {
                    assert_eq!(form.call, None, "{name}");
                }
                for (key, property) in &form.properties {
                    let property = known(property);
                    let custom = key.ends_with("_custom") || key.ends_with("_note");
                    assert_eq!(property.custom.clone().read().is_some(), custom, "{name}: {key}");
                }
                assert!(
                    form.properties.iter().any(|(_, p)| matches!(known(p).kind, FieldKind::Single { .. } | FieldKind::Multi { .. })),
                    "{name}"
                );
            }
        }
        assert_eq!(forms, 19);
        for (method, kind) in [
            ("terminal/create", TerminalMethod::Create),
            ("terminal/output", TerminalMethod::Output),
            ("terminal/wait_for_exit", TerminalMethod::Wait),
            ("terminal/kill", TerminalMethod::Kill),
            ("terminal/release", TerminalMethod::Release),
        ] {
            assert_eq!(request_kind(method), RequestKind::Terminal(kind), "{method}");
        }
        assert_eq!(
            notification_kind("session/update"),
            NotificationKind::SessionUpdate
        );
        assert_eq!(
            notification_kind("$/cancel_request"),
            NotificationKind::CancelRequest
        );
        for method in ["auth/status_update", "_auth/status_update"] {
            assert_eq!(notification_kind(method), NotificationKind::AuthStatus, "{method}");
        }
        assert_eq!(notification_kind("_account/changed"), NotificationKind::Other);
    }

    #[test]
    fn a_stop_reason_brindle_does_not_know_keeps_its_name() {
        assert_eq!(
            prompt_result(&json!({"stopReason": "paused_for_review"})).map(|answered| answered.stop),
            Ok(StopReason::Other {
                name: "paused_for_review".into()
            })
        );
        // An answer without `_meta` is as before: no failure record.
        assert_eq!(
            prompt_result(&json!({"stopReason": "cancelled"})),
            Ok(Answered {
                stop: StopReason::Cancelled,
                failure: AirRecord::Absent,
                usage: AnswerUsage::default(),
            })
        );
        assert!(prompt_result(&json!({})).is_err());
    }

    /// The `session/prompt` answer to request `id` in a captured log.
    fn captured_answer(log: &str, id: u64) -> Value {
        log.lines()
            .filter_map(|line| line.strip_prefix("a>c\t"))
            .filter_map(|json| serde_json::from_str::<Value>(json).ok())
            .find(|message| message["id"] == json!(id) && message["result"].get("stopReason").is_some())
            .map(|message| message["result"].clone())
            .expect("the prompt's answer")
    }

    fn tokens(input: u64, output: u64, cache_read: u64, cache_write: u64, thinking: Option<u64>) -> Tokens {
        Tokens {
            input: Some(input),
            output: Some(output),
            cache_read: Some(cache_read),
            cache_write: Some(cache_write),
            thinking,
        }
    }

    /// `agents-usage-ledger` decision 6: Claude's answer, its `usage` and
    /// the turn's tokens per model, the background model beside the main
    /// one, under Claude's cache-write key.
    #[test]
    fn claudes_answer_reports_its_usage_and_each_models() {
        const LOG: &str = include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.113.0-usage-cost.log");
        let usage = prompt_result(&captured_answer(LOG, 3)).unwrap().usage;
        assert_eq!(usage.tokens, Some(tokens(2, 4, 18047, 25608, None)));
        assert_eq!(
            usage.models,
            [
                ("claude-haiku-5-5".to_owned(), tokens(1179, 16, 0, 0, Some(0))),
                ("claude-sonnet-5-5".to_owned(), tokens(2, 4, 18047, 25608, Some(0))),
            ]
        );
        assert_eq!(usage.odd, 0);
    }

    /// Codex's answer: `thoughtTokens`, and the model's tokens under
    /// Codex's cache-write key.
    #[test]
    fn codexs_answer_reports_its_usage_and_its_models() {
        const LOG: &str = include_str!("../../../tests/fixtures/acp/codex-2.12.1-attach-link-at-home.log");
        let usage = prompt_result(&captured_answer(LOG, 3)).unwrap().usage;
        assert_eq!(usage.tokens, Some(tokens(3411, 7, 11008, 0, Some(0))));
        assert_eq!(usage.models, [("gpt-6-luna".to_owned(), tokens(3411, 7, 11008, 0, Some(0)))]);
        assert_eq!(usage.odd, 0);
    }

    /// Antigravity's and Copilot's answers: `usage` alone, no models.
    #[test]
    fn antigravitys_and_copilots_answers_report_their_usage_alone() {
        const AGY: &str = include_str!("../../../tests/fixtures/acp/agy-1.5.17-usage-cost.log");
        const COPILOT: &str = include_str!("../../../tests/fixtures/acp/copilot-1.0.117-usage-cost.log");
        let agy = prompt_result(&captured_answer(AGY, 3)).unwrap().usage;
        assert_eq!(agy, AnswerUsage { tokens: Some(tokens(11312, 30, 0, 0, Some(25))), models: vec![], odd: 0 });
        let copilot = prompt_result(&captured_answer(COPILOT, 4)).unwrap().usage;
        assert_eq!(copilot, AnswerUsage { tokens: Some(tokens(33456, 10, 15872, 0, Some(0))), models: vec![], odd: 0 });
    }

    /// An answer without usage reports none; each field of the wrong type
    /// is absent and counted, the rest read.
    #[test]
    fn odd_usage_fields_are_absent_and_counted() {
        let usage = |result: Value| prompt_result(&result).unwrap().usage;
        assert_eq!(usage(json!({"stopReason": "end_turn"})), AnswerUsage::default());
        assert_eq!(usage(json!({"stopReason": "end_turn", "usage": null})), AnswerUsage::default());
        let odd = usage(json!({"stopReason": "end_turn",
            "usage": {"inputTokens": -1, "outputTokens": 1.5, "cachedReadTokens": "3", "cachedWriteTokens": null, "thoughtTokens": 4}}));
        assert_eq!(odd.tokens, Some(Tokens { thinking: Some(4), ..Tokens::default() }));
        assert_eq!(odd.odd, 3);
        assert_eq!(usage(json!({"stopReason": "end_turn", "usage": [1]})).odd, 1);
        let models = usage(json!({"stopReason": "end_turn", "_meta": {"quota": {"model_usage": [
            {"model": "m", "token_count": {"inputTokens": 1, "outputTokens": true}},
            {"model": 7, "token_count": {}},
            {"model": "n"},
            {"token_count": {}}
        ]}}}));
        assert_eq!(models.tokens, None);
        assert_eq!(models.models, [("m".to_owned(), Tokens { input: Some(1), ..Tokens::default() })]);
        assert_eq!(models.odd, 4);
        assert_eq!(usage(json!({"stopReason": "end_turn", "_meta": {"quota": {"model_usage": {}}}})).odd, 1);
        let many: Vec<Value> = (0..20).map(|n| json!({"model": format!("m{n}"), "token_count": {}})).collect();
        let many = usage(json!({"stopReason": "end_turn", "_meta": {"quota": {"model_usage": many}}}));
        assert_eq!((many.models.len(), many.odd), (MAX_ANSWER_MODELS, 4));
    }

    /// `agents-air-extensions` decision 7: the answer's failure record,
    /// read, unread, and absent from a `_meta` holding other keys.
    #[test]
    fn a_prompt_answer_carries_its_failure_record() {
        let answer = |record: Value| {
            json!({"stopReason": "end_turn", "_meta": {"jetbrains": {"air": {"version": 1, "sessionFailure": record}}}})
        };
        let read = prompt_result(&answer(json!({"id": "i1", "revision": 1, "category": "limit",
            "severity": "error", "title": "Usage limit reached", "actions": ["retry"]})))
        .unwrap();
        assert_eq!(read.stop, StopReason::EndTurn);
        let AirRecord::Read(failure) = read.failure else {
            panic!("{read:?}");
        };
        assert_eq!((failure.incident.as_str(), failure.title.as_str()), ("i1", "Usage limit reached"));
        let unread = prompt_result(&answer(json!({"id": "i1", "revision": 0, "severity": "error", "title": "x"})));
        assert!(matches!(unread, Ok(Answered { failure: AirRecord::Unread { .. }, .. })), "{unread:?}");
        let other = prompt_result(&json!({"stopReason": "end_turn", "_meta": {"claudeCode": {}}}));
        assert!(matches!(other, Ok(Answered { failure: AirRecord::Absent, .. })), "{other:?}");
    }

    fn rpc_error(code: i64, data: Option<Value>) -> RpcError {
        RpcError {
            code,
            message: String::new(),
            data,
        }
    }

    #[test]
    fn minus_32000_is_a_login_demand() {
        assert_eq!(failure(&rpc_error(-32000, None)), Failure::AuthRequired);
        // A list of versions doesn't make it a version refused.
        let data = Some(json!({"supported": [2]}));
        assert_eq!(failure(&rpc_error(-32000, data)), Failure::AuthRequired);
    }

    #[test]
    fn minus_32022_with_versions_names_them() {
        let data = Some(json!({"requested": 1, "supported": [2, 3]}));
        assert_eq!(
            failure(&rpc_error(-32022, data)),
            Failure::VersionRefused {
                supported: Some(vec![2, 3])
            }
        );
    }

    #[test]
    fn minus_32022_without_a_list_names_none() {
        for data in [
            None,
            Some(json!({})),
            Some(json!({"supported": []})),
            Some(json!({"supported": ["2"]})),
            Some(json!({"supported": [70000]})),
            Some(json!("2")),
        ] {
            assert_eq!(
                failure(&rpc_error(-32022, data.clone())),
                Failure::VersionRefused { supported: None },
                "{data:?}"
            );
        }
    }

    #[test]
    fn any_other_code_is_another_failure() {
        for code in [-32002, -32603, -32601, -32600, -32001, 1, 0] {
            let data = Some(json!({"supported": [2]}));
            assert_eq!(failure(&rpc_error(code, data)), Failure::Other, "{code}");
        }
        // A rewind's unknown cursor (`agents-air-session-management`, R2).
        let data = Some(json!({"cursorId": "before:x"}));
        assert_eq!(failure(&rpc_error(-32602, data)), Failure::InvalidParams);
    }

    /// `session/fork`'s answer: its `sessionId`, as both adapters and
    /// Antigravity answered it (R3), the rest unread.
    #[test]
    fn a_forks_answer_gives_its_session_id() {
        assert_eq!(
            fork_result(&json!({"sessionId": "f1", "modes": {"currentModeId": "x"}})),
            Ok("f1".to_owned())
        );
        for answer in [json!({}), json!({"sessionId": 7}), json!(null), json!("f1")] {
            assert!(fork_result(&answer).is_err(), "{answer}");
        }
    }

    /// OpenSpec change `agents-remote-control`, task 2.3: each severity is a
    /// level, an unknown one information; a missing title leaves the
    /// description, and one that says nothing is ignored.
    #[test]
    fn a_notice_is_read_by_its_severity() {
        let read = |update: Value| {
            let mut update = update;
            update["sessionUpdate"] = json!("notice");
            session_update(json!({"sessionId": "s", "update": update})).map(|read| read.update)
        };
        let notice = |level, title: &str, description: Option<&str>| {
            Ok(Update::Notice(AgentNotice { level, title: title.into(), description: description.map(str::to_owned) }))
        };
        for (severity, level) in [
            ("info", NoticeLevel::Info),
            ("warning", NoticeLevel::Warning),
            ("error", NoticeLevel::Error),
            ("celebration", NoticeLevel::Info),
            ("_vendor", NoticeLevel::Info),
        ] {
            assert_eq!(read(json!({"severity": severity, "title": "T", "description": "D"})), notice(level, "T", Some("D")));
        }
        for severity in [json!(null), json!(7), json!(["error"])] {
            assert_eq!(read(json!({"severity": severity, "title": "T"})), notice(NoticeLevel::Info, "T", None));
        }
        for none in [json!(null), json!(""), json!(" \n"), json!(3), json!({"text": "D"})] {
            assert_eq!(read(json!({"title": "T", "description": none.clone(), "_meta": {"a": 1}})), notice(NoticeLevel::Info, "T", None));
            assert_eq!(read(json!({"title": none.clone(), "description": "D"})), notice(NoticeLevel::Info, "", Some("D")));
            assert_eq!(read(json!({"title": none.clone(), "description": none})), Ok(Update::Ignored { kind: "notice".into() }));
        }
        assert_eq!(read(json!({})), Ok(Update::Ignored { kind: "notice".into() }));
    }

    #[test]
    fn an_unknown_update_kind_is_ignored_not_rejected() {
        let update = session_update(json!({
            "sessionId": "s",
            "update": {"sessionUpdate": "brand_new_kind", "payload": 1}
        }));
        assert_eq!(
            update.map(|u| u.update),
            Ok(Update::Ignored {
                kind: "brand_new_kind".into()
            })
        );
    }

    fn object(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
                panic!("not an object")
            }
        }
    }

    /// A `session_info_update`'s title and `updatedAt` are each kept,
    /// cleared or set, and every other key, an odd-typed title or time
    /// among them, is kept as sent (`agents-session-info` decision 14).
    #[test]
    fn a_session_info_update_reads_its_title_and_time_and_keeps_every_other_key() {
        let set = |text: &str| Patch::Set(text.to_owned());
        let rows = [
            (json!({"_meta": {"codex": {}}}), Patch::Keep, Patch::Keep, json!({"_meta": {"codex": {}}})),
            (json!({"title": null, "updatedAt": null}), Patch::Clear, Patch::Clear, json!({})),
            (
                json!({"title": "Hello.txt file creation", "updatedAt": "2026-11-25T02:15:11.854Z"}),
                set("Hello.txt file creation"),
                set("2026-11-25T02:15:11.854Z"),
                json!({}),
            ),
            (json!({"title": ""}), set(""), Patch::Keep, json!({})),
            // Any other type is no title or time, kept as sent: the update
            // stays.
            (json!({"title": 7}), Patch::Keep, Patch::Keep, json!({"title": 7})),
            (json!({"title": ["a"]}), Patch::Keep, Patch::Keep, json!({"title": ["a"]})),
            (json!({"title": {"text": "a"}}), Patch::Keep, Patch::Keep, json!({"title": {"text": "a"}})),
            (json!({"title": true, "updatedAt": 17}), Patch::Keep, Patch::Keep, json!({"title": true, "updatedAt": 17})),
            // A key ACP doesn't define yet.
            (json!({"title": "T", "pinned": true}), set("T"), Patch::Keep, json!({"pinned": true})),
        ];
        for (fields, title, updated_at, rest) in rows {
            let mut update = json!({"sessionUpdate": "session_info_update"});
            for (key, value) in fields.as_object().into_iter().flatten() {
                update[key] = value.clone();
            }
            assert_eq!(
                session_update(json!({"sessionId": "s", "update": update})).map(|u| u.update),
                Ok(Update::SessionInfo(InfoUpdate {
                    title,
                    updated_at,
                    rest: object(rest),
                    failure: AirRecord::Absent,
                    replay_end: AirRecord::Absent,
                    suggestion: AirRecord::Absent,
                    activity: None,
                    goal: AirRecord::Absent,
                })),
                "{fields}"
            );
        }
    }

    /// `agents-form-elicitation` decision 14: Codex's thread status reads
    /// as the agent's activity, `active` alone as active, and stays in what
    /// is kept; an absent or unreadable one is no activity.
    #[test]
    fn session_info_reads_codexs_thread_status_and_keeps_it() {
        let rows = [
            (json!({"type": "active"}), Some(Activity::Active)),
            (json!({"type": "idle"}), Some(Activity::Inactive)),
            (json!({"type": "systemError"}), Some(Activity::Inactive)),
            (json!({"type": 7}), None),
            (json!("active"), None),
        ];
        for (status, activity) in rows {
            let meta = json!({"codex": {"threadStatus": status}});
            let update = json!({"sessionUpdate": "session_info_update", "_meta": meta});
            let Ok(SessionUpdate { update: Update::SessionInfo(info), .. }) =
                session_update(json!({"sessionId": "s", "update": update}))
            else {
                panic!("not a session info update");
            };
            assert_eq!(info.activity, activity, "{status}");
            assert_eq!(info.rest.get("_meta"), Some(&meta), "{status}");
        }
        let update = json!({"sessionUpdate": "session_info_update", "title": "T"});
        let Ok(SessionUpdate { update: Update::SessionInfo(info), .. }) =
            session_update(json!({"sessionId": "s", "update": update}))
        else {
            panic!("not a session info update");
        };
        assert_eq!(info.activity, None);
    }

    /// `agents-air-extensions` decision 12: the keys the reducer reads are
    /// read and taken out of what is kept; the rest of `_meta` stays.
    #[test]
    fn session_info_reads_and_takes_out_the_air_keys() {
        let update = json!({"sessionUpdate": "session_info_update", "_meta": {
            "promptSuggestions": {"suggestions": [{"text": "Run the tests"}]},
            "jetbrains": {"air": {"version": 1, "loadReplayEnd": true, "future": "g",
                "goal": {"objective": "o", "status": "active"},
                "sessionFailure": {"id": "i", "revision": 1, "category": "service", "severity": "warning", "title": "Slow", "actions": []}}},
            "claudeCode": {"x": 1}}});
        let Ok(SessionUpdate { update: Update::SessionInfo(info), .. }) =
            session_update(json!({"sessionId": "s", "update": update}))
        else {
            panic!("not session info");
        };
        assert_eq!(info.replay_end, AirRecord::Read(()));
        assert_eq!(info.suggestion, AirRecord::Read(Some("Run the tests".into())));
        assert!(matches!(&info.failure, AirRecord::Read(failure) if failure.title == "Slow"));
        // And the goal (`agents-air-background-work`, decision 12).
        assert!(matches!(&info.goal, AirRecord::Read(Some(snapshot)) if snapshot.goal.objective == "o"));
        assert_eq!(
            Value::Object(info.rest),
            json!({"_meta": {"jetbrains": {"air": {"version": 1, "future": "g"}}, "claudeCode": {"x": 1}}})
        );
        // Without them, nothing is read and `_meta` is kept whole.
        let update = json!({"sessionUpdate": "session_info_update", "_meta": {"claudeCode": {"x": 1}}});
        let Ok(SessionUpdate { update: Update::SessionInfo(info), .. }) =
            session_update(json!({"sessionId": "s", "update": update}))
        else {
            panic!("not session info");
        };
        assert_eq!((info.failure, info.replay_end, info.suggestion), (AirRecord::Absent, AirRecord::Absent, AirRecord::Absent));
        assert_eq!(Value::Object(info.rest), json!({"_meta": {"claudeCode": {"x": 1}}}));
    }

    #[test]
    fn an_unknown_tool_kind_is_other_and_an_unknown_status_is_left_out() {
        let Ok(SessionUpdate {
            update: Update::ToolChanged(change),
            ..
        }) = session_update(json!({
            "sessionId": "s",
            "update": {"sessionUpdate": "tool_call_update", "toolCallId": "c", "kind": "teleport", "status": "paused"}
        }))
        else {
            panic!("did not decode");
        };
        assert_eq!(change.kind, Patch::Set(ToolKind::Other));
        assert_eq!(change.status, Patch::Keep);
        assert_eq!(change.title, Patch::Keep);
    }

    /// OpenSpec change `agents-ui-reference-gaps`, decision 3: a
    /// `resource_link` keeps its URI, name, title and description, each
    /// cleaned and cut (the URI at `MAX_CITATION_URI`, the rest at
    /// `MAX_CITATION_TEXT`), dropping its type and size; one
    /// with only a URI and a name has no title or description; one with no
    /// URI is the placeholder's kind.
    #[test]
    fn a_resource_link_keeps_its_fields() {
        let link = |content: Value| {
            session_update(json!({"sessionId": "s",
                "update": {"sessionUpdate": "agent_message_chunk", "content": content}}))
            .map(|u| u.update)
        };
        let long = "é".repeat(MAX_CITATION_TEXT);
        assert_eq!(
            link(json!({"type": "resource_link", "uri": "https://docs.rs/serde", "name": "serde\u{1b}",
                "title": "serde - Rust", "description": long, "mimeType": "text/html", "size": 12})),
            Ok(agent_chunk(Content::Link {
                uri: "https://docs.rs/serde".into(),
                name: "serde\u{fffd}".into(),
                title: Some("serde - Rust".into()),
                description: Some("é".repeat(MAX_CITATION_TEXT / 2)),
            }))
        );
        assert_eq!(
            link(json!({"type": "resource_link", "uri": "file:///n.md", "name": "n.md"})),
            Ok(agent_chunk(Content::Link {
                uri: "file:///n.md".into(),
                name: "n.md".into(),
                title: None,
                description: None,
            }))
        );
        assert_eq!(
            link(json!({"type": "resource_link", "uri": " ", "name": "n"})),
            Ok(agent_chunk(Content::Other(ContentKind::ResourceLink)))
        );
    }

    /// An agent chunk with no phase.
    fn agent_chunk(content: Content) -> Update {
        Update::AgentChunk { content, phase: None, message: None }
    }

    /// An agent chunk's phase is read from its AIR record; an unknown one,
    /// another record version or none gives no phase, and the text is kept
    /// (`agents-air-codex`, decision 2).
    #[test]
    fn an_agent_chunk_keeps_its_phase() {
        let chunk = |meta: Value| {
            session_update(json!({"sessionId": "s", "update": {"sessionUpdate": "agent_message_chunk",
                "messageId": "m1", "content": {"type": "text", "text": "Hi"}, "_meta": meta}}))
            .map(|u| u.update)
        };
        let text = || Content::Text("Hi".into());
        assert_eq!(
            chunk(json!({"jetbrains": {"air": {"version": 1, "phase": "commentary"}}})),
            Ok(Update::AgentChunk { content: text(), phase: Some(MessagePhase::Commentary), message: Some("m1".into()) })
        );
        assert_eq!(
            chunk(json!({"jetbrains": {"air": {"version": 1, "phase": "final_answer"}}})),
            Ok(Update::AgentChunk { content: text(), phase: Some(MessagePhase::FinalAnswer), message: Some("m1".into()) })
        );
        for meta in [
            json!({"jetbrains": {"air": {"version": 1, "phase": "summary"}}}),
            json!({"jetbrains": {"air": {"version": 2, "phase": "commentary"}}}),
            json!({"codex": {"phase": "commentary"}}),
            json!(null),
        ] {
            assert_eq!(
                chunk(meta.clone()),
                Ok(Update::AgentChunk { content: text(), phase: None, message: Some("m1".into()) }),
                "{meta}"
            );
        }
    }

    /// A Markdown plan update with AIR's `contentDelta` appends; one whose
    /// delta can't be read is unreadable, never the plan emptied
    /// (`agents-air-codex`, decision 6).
    #[test]
    fn a_markdown_plan_update_with_a_delta_appends() {
        let update = |meta: Value| {
            plan_update(&json!({"sessionUpdate": "plan_update",
                "plan": {"type": "markdown", "planId": "p1", "content": ""}, "_meta": meta}))
        };
        assert_eq!(
            update(json!({"jetbrains": {"air": {"version": 1, "contentDelta": "\n2. Fix it."}}})),
            PlanChange::Append { id: "p1".into(), text: "\n2. Fix it.".into() }
        );
        assert_eq!(
            update(json!({"jetbrains": {"air": {"version": 1, "contentDelta": 3}}})),
            PlanChange::Unreadable { what: "its appended text".into() }
        );
        assert!(matches!(update(json!({})), PlanChange::Set { .. }));
    }

    /// `/plan`'s `setConfigOption` is kept as the option it sets
    /// (`agents-air-codex`, decision 5); `/goal`'s `prefixPrompt` as the
    /// start of a prompt (`agents-air-background-work`, decision 12).
    #[test]
    fn a_command_keeps_the_option_it_sets() {
        let update = json!({"availableCommands": [
            {"name": "plan", "description": "Turn plan mode on.", "input": null, "_meta": {"jetbrains": {"air":
                {"version": 1, "commandAction": {"kind": "setConfigOption", "configId": "collaboration_mode",
                    "value": "plan", "resetValue": "default", "presentation": "state"}}}}},
            {"name": "goal", "description": "Set a goal.", "_meta": {"jetbrains": {"air":
                {"version": 1, "commandAction": {"kind": "prefixPrompt", "presentation": "state"}}}}},
            {"name": "odd", "description": "Odd.", "_meta": {"jetbrains": {"air":
                {"version": 1, "commandAction": {"kind": "openPanel"}}}}},
        ]});
        let Ok(Update::Commands { commands, unreadable: 0 }) = commands(&update) else {
            panic!("not commands");
        };
        // `/goal`'s `prefixPrompt` is kept as the start of a prompt
        // (`agents-air-background-work`, decision 12); nothing else is.
        let prefixes: Vec<bool> = commands.iter().map(|command| command.prefix).collect();
        assert_eq!(prefixes, [false, true, false]);
        let sets: Vec<Option<SetsOption>> = commands.into_iter().map(|command| command.sets).collect();
        assert_eq!(
            sets,
            [
                Some(SetsOption {
                    option: "collaboration_mode".into(),
                    value: "plan".into(),
                    reset: Some("default".into()),
                }),
                None,
                None,
            ]
        );
    }

    #[test]
    fn a_non_text_chunk_is_other_content() {
        let update = session_update(json!({
            "sessionId": "s",
            "update": {"sessionUpdate": "agent_message_chunk",
                       "content": {"type": "image", "data": "", "mimeType": "image/png"}}
        }));
        assert_eq!(
            update.map(|u| u.update),
            Ok(agent_chunk(Content::Other(ContentKind::Image)))
        );
    }

    #[test]
    fn a_permission_option_kind_brindle_does_not_know_is_kept_as_text() {
        let request = permission_request(json!({
            "sessionId": "s",
            "toolCall": {"toolCallId": "c", "title": "T"},
            "options": [
                {"optionId": "a", "name": "Allow", "kind": "allow_once"},
                {"optionId": "s", "name": "Session", "kind": "allow_for_session"},
                {"optionId": "x", "name": "No kind"}
            ]
        }));
        let Ok(request) = request else {
            panic!("did not decode");
        };
        assert_eq!(
            request.options,
            [
                RequestedOption {
                    id: "a".into(),
                    name: "Allow".into(),
                    kind: OptionKind::Known(PermissionKind::AllowOnce),
                },
                RequestedOption {
                    id: "s".into(),
                    name: "Session".into(),
                    kind: OptionKind::Unknown {
                        name: "allow_for_session".into()
                    },
                },
            ]
        );
        assert_eq!(request.call.read().map(|c| c.title), Some(Patch::Set("T".into())));
    }

    #[test]
    fn a_permission_request_without_options_fails_but_keeps_its_id() {
        let line = r#"{"jsonrpc":"2.0","id":"7","method":"session/request_permission","params":{"sessionId":"s"}}"#;
        let Message::Request { id, params, .. } = ok(line) else {
            panic!("not a request");
        };
        assert!(permission_request(params).is_err());
        assert_eq!(id.encode(), r#""7""#);
    }

    #[test]
    fn a_cancel_request_names_the_withdrawn_id() {
        assert_eq!(cancel_request(&json!({"requestId": 0})), Ok(Id::number(0)));
        assert_eq!(
            cancel_request(&json!({"requestId": "1"})).map(|id| id.encode()),
            Ok(r#""1""#.into())
        );
        assert!(cancel_request(&json!({})).is_err());
    }

    /// `agents-session-list`'s captures (its task 1.1): each agent's
    /// `session/list` answers.
    const LIST_CAPTURES: [(&str, &[u8]); 4] = [
        (
            "antigravity-1.5.16-list",
            include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.16-list.log"),
        ),
        (
            "claude-agent-acp-0.112.0-list",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.112.0-list.log"),
        ),
        (
            "codex-acp-2.12.0-list",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.0-list.log"),
        ),
        (
            "copilot-1.0.116-list",
            include_bytes!("../../../tests/fixtures/acp/copilot-1.0.116-list.log"),
        ),
    ];

    /// Each agent of the list captures offers `list`, and each of its
    /// answers reads whole, entry for entry, with the cursor it sent.
    #[test]
    fn the_captured_lists_read_whole() {
        for (name, log) in LIST_CAPTURES {
            let text = std::str::from_utf8(log).unwrap();
            let mut lists = Vec::new();
            let mut answers = 0;
            for line in text.lines() {
                let (dir, json) = line.split_once('\t').unwrap();
                let value: Value = serde_json::from_str(json).unwrap();
                if dir == "c>a" && value["method"] == "session/list" {
                    lists.push(value["id"].clone());
                }
                if dir != "a>c" {
                    continue;
                }
                if value["id"] == json!(1) {
                    let initialized = initialize_result(value["result"].clone()).unwrap();
                    assert!(initialized.lists, "{name}: lists");
                }
                if lists.contains(&value["id"]) {
                    let result = &value["result"];
                    let listing = list_result(result).unwrap();
                    let sent = result["sessions"].as_array().unwrap();
                    assert_eq!(listing.unreadable(), 0, "{name}");
                    assert_eq!(listing.conversations().count(), sent.len(), "{name}");
                    for (listed, sent) in listing.conversations().zip(sent) {
                        assert_eq!(listed.id, sent["sessionId"].as_str().unwrap(), "{name}");
                        assert_eq!(listed.cwd, sent["cwd"].as_str().unwrap(), "{name}");
                        assert_eq!(listed.title.as_deref(), sent["title"].as_str(), "{name}");
                        assert_eq!(listed.updated.as_deref(), sent["updatedAt"].as_str(), "{name}");
                    }
                    assert_eq!(listing.next.as_deref(), result["nextCursor"].as_str(), "{name}");
                    answers += 1;
                }
            }
            assert_eq!(answers, 3, "{name}: an answer to each list");
        }
    }

    #[test]
    fn an_unreadable_conversation_is_lost_alone() {
        let listing = list_result(&json!({
            "sessions": [
                {"sessionId": "a", "cwd": "/w", "title": "First", "updatedAt": "2026-11-26T18:05:00Z"},
                {"cwd": "/w", "title": "no id"},
                {"sessionId": "c", "cwd": "/w", "title": 7, "updatedAt": null},
                "not an object",
                {"sessionId": "e"}
            ],
            "nextCursor": "p2"
        }))
        .unwrap();
        let ids: Vec<&str> = listing.conversations().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["a", "c"]);
        assert_eq!(listing.unreadable(), 3);
        let places: Vec<bool> = listing.rows.iter().map(|row| matches!(row, ListedRow::Read(_))).collect();
        assert_eq!(places, [true, false, true, false, false], "each row in its place");
        let second = listing.conversations().nth(1).expect("c");
        assert_eq!(second.title, None);
        assert_eq!(second.updated, None);
        assert_eq!(listing.next.as_deref(), Some("p2"));
        assert_eq!(list_result(&json!({"sessions": []})).unwrap(), Listing::default());
        assert!(list_result(&json!({"sessions": {}})).is_err());
        assert!(list_result(&json!([])).is_err());
        assert_eq!(list_result(&json!({"sessions": [], "nextCursor": 3})).unwrap().next, None);
    }

    #[test]
    fn a_list_request_names_its_directory_and_cursor() {
        let line = |cursor| {
            String::from_utf8(crate::acp::v1::encode::encode(crate::acp::forms::Request::List {
                id: 9,
                cwd: "/home/u/src",
                cursor,
                index: None,
            }))
            .unwrap()
        };
        assert_eq!(
            line(None),
            "{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"session/list\",\"params\":{\"cwd\":\"/home/u/src\"}}\n"
        );
        assert_eq!(
            line(Some("p\"2")),
            "{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"session/list\",\"params\":{\"cwd\":\"/home/u/src\",\"cursor\":\"p\\\"2\"}}\n"
        );
    }

    #[test]
    fn a_list_capability_is_read_from_initialize() {
        let lists = |caps: Value| {
            initialize_result(json!({"protocolVersion": 1, "agentCapabilities": {"sessionCapabilities": caps}}))
                .unwrap()
                .lists
        };
        assert!(lists(json!({"list": {}})));
        assert!(!lists(json!({})));
        assert!(!lists(json!({"resume": {}})));
    }

    /// The captured sessions (task 1.2 and the later captures), each line
    /// `c>a` or `a>c`, a tab, then the line as sent.
    const CAPTURES: [(&str, &[u8]); 16] = [
        (
            "antigravity-1.5.16-reject",
            include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.16-reject.log"),
        ),
        (
            "antigravity-1.5.16-trusted-workspace",
            include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.16-trusted-workspace.log"),
        ),
        (
            "claude-agent-acp-0.112.0-auto",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.112.0-auto.log"),
        ),
        (
            "claude-agent-acp-0.112.0-haiku-reject",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.112.0-haiku-reject.log"),
        ),
        (
            "claude-agent-acp-0.112.0-reject",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.112.0-reject.log"),
        ),
        (
            "claude-code-acp-0.16.2-reject",
            include_bytes!("../../../tests/fixtures/acp/claude-code-acp-0.16.2-reject.log"),
        ),
        (
            "codex-acp-2.12.0-reject",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.0-reject.log"),
        ),
        (
            "copilot-1.0.115-reject",
            include_bytes!("../../../tests/fixtures/acp/copilot-1.0.115-reject.log"),
        ),
        (
            "gemini-0.71.1-login-on-stdout",
            include_bytes!("../../../tests/fixtures/acp/gemini-0.71.1-login-on-stdout.log"),
        ),
        (
            "handwritten-unknown-values",
            include_bytes!("../../../tests/fixtures/acp/handwritten-unknown-values.log"),
        ),
        // `agents-tool-content` task 1.1.
        (
            "antigravity-1.5.16-edit-run",
            include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.16-edit-run.log"),
        ),
        (
            "antigravity-1.5.16-edit-run-terminal",
            include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.16-edit-run-terminal.log"),
        ),
        (
            "claude-agent-acp-0.112.0-edit-run",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.112.0-edit-run.log"),
        ),
        (
            "claude-agent-acp-0.112.0-edit-run-terminal",
            include_bytes!(
                "../../../tests/fixtures/acp/claude-agent-acp-0.112.0-edit-run-terminal.log"
            ),
        ),
        (
            "codex-acp-2.12.0-edit-run",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.0-edit-run.log"),
        ),
        (
            "codex-acp-2.12.0-edit-run-terminal",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.0-edit-run-terminal.log"),
        ),
    ];

    /// The elicitation captures (`agents-form-elicitation` task 1.1), apart
    /// from [`CAPTURES`], whose tests pin what each of those agents' starts
    /// and turns hold: these sessions cancel, prompt twice and answer
    /// requests, which the capture script sent as notifications and
    /// responses.
    pub(crate) const ELICITATION_CAPTURES: [(&str, &[u8]); 8] = [
        (
            "claude-agent-acp-0.117.1-elicitation-single",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-elicitation-single.log"),
        ),
        (
            "claude-agent-acp-0.117.1-elicitation-multi",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-elicitation-multi.log"),
        ),
        (
            "claude-agent-acp-0.117.1-elicitation-two",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-elicitation-two.log"),
        ),
        (
            "codex-acp-2.14.0-elicitation-codex-plan",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-elicitation-codex-plan.log"),
        ),
        (
            "codex-acp-2.14.0-elicitation-codex-default",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-elicitation-codex-default.log"),
        ),
        (
            "codex-acp-2.14.0-elicitation-late-cancel",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-elicitation-late-cancel.log"),
        ),
        (
            "codex-acp-2.14.0-elicitation-late-prompt",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-elicitation-late-prompt.log"),
        ),
        (
            "codex-acp-2.14.0-elicitation-two-forms",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-elicitation-two-forms.log"),
        ),
    ];

    /// What the second step made of a captured line from the agent.
    #[derive(Debug, PartialEq, Eq)]
    #[allow(clippy::large_enum_variant, reason = "a test's reading of one line")]
    enum Decoded {
        Update(Update),
        Permission(PermissionRequest),
        Elicitation(Elicitation),
        Initialized(Initialized),
        NewSession,
        Stopped(StopReason),
        /// A response to a request Brindle never sends (`session/set_mode`,
        /// `session/set_model`, `session/set_config_option`).
        NotBrindles,
        Ignored,
        Bad(String),
    }

    /// Splits a capture into its lines, as (direction, line).
    fn capture_lines(bytes: &[u8]) -> Vec<(&str, &[u8])> {
        bytes
            .split(|b| *b == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| {
                let tab = line
                    .iter()
                    .position(|b| *b == b'\t')
                    .unwrap_or_else(|| panic!("no tab"));
                let direction = std::str::from_utf8(&line[..tab]).unwrap_or_default();
                assert!(direction == "c>a" || direction == "a>c", "{direction}");
                (direction, &line[tab + 1..])
            })
            .collect()
    }

    /// Decodes every line of a capture, both directions, and returns what
    /// each line from the agent became.
    fn decode_capture(bytes: &[u8]) -> (usize, Vec<Result<Decoded, Malformed>>) {
        let lines = capture_lines(bytes);
        let mut sent: HashMap<String, String> = HashMap::new();
        let mut decoded = Vec::new();
        for (direction, line) in &lines {
            let message = decode(line);
            if *direction == "c>a" {
                // What the capture script sent is JSON-RPC too.
                match message {
                    Ok(Message::Request { id, method, .. }) => {
                        sent.insert(id.encode(), method);
                    }
                    // A cancel, and answers to the agent's requests, a
                    // withdrawn one's `-32800` among them (the elicitation
                    // captures).
                    Ok(Message::Response { .. } | Message::Notification { .. } | Message::Error { .. }) => {}
                    other => panic!("client line: {other:?}"),
                }
                continue;
            }
            decoded.push(message.map(|message| {
                match message {
                    Message::Notification { method, params } => match notification_kind(&method) {
                        NotificationKind::SessionUpdate => session_update(params)
                            .map_or_else(|e| Decoded::Bad(e.0), |u| Decoded::Update(u.update)),
                        NotificationKind::CancelRequest => Decoded::Ignored,
                        NotificationKind::Quota | NotificationKind::AuthStatus | NotificationKind::Other => Decoded::Ignored,
                    },
                    Message::Request { method, params, .. } => match request_kind(&method) {
                        RequestKind::Permission => permission_request(params)
                            .map_or_else(|e| Decoded::Bad(e.0), Decoded::Permission),
                        RequestKind::Elicitation => elicitation(params)
                            .map_or_else(|e| Decoded::Bad(e.0), Decoded::Elicitation),
                        RequestKind::Terminal(_) | RequestKind::Unoffered => Decoded::Ignored,
                    },
                    Message::Response { id, result } => {
                        match sent.get(&id.encode()).map(String::as_str) {
                            Some("initialize") => initialize_result(result)
                                .map_or_else(|e| Decoded::Bad(e.0), Decoded::Initialized),
                            Some("session/new") => new_session_result(result)
                                .map_or_else(|e| Decoded::Bad(e.0), |_| Decoded::NewSession),
                            Some("session/prompt") => prompt_result(&result)
                                .map_or_else(|e| Decoded::Bad(e.0), |answered| Decoded::Stopped(answered.stop)),
                            Some(_) => Decoded::NotBrindles,
                            None => panic!("a response to nothing sent: {}", id.encode()),
                        }
                    }
                    Message::Error { error, .. } => Decoded::Bad(error.message),
                }
            }));
        }
        (lines.len(), decoded)
    }

    // --- commands and options (agents-commands) -------------------------

    fn option_ids(offered: &Offered) -> Vec<&str> {
        offered
            .options
            .iter()
            .map(|offered| offered.option.id.as_str())
            .collect()
    }

    fn select(id: &str, category: &str, current: &str, values: &[&str]) -> Value {
        let options: Vec<Value> = values
            .iter()
            .map(|value| json!({"value": value, "name": value.to_uppercase()}))
            .collect();
        json!({"id": id, "name": id, "category": category, "type": "select",
               "currentValue": current, "options": options})
    }

    /// Every captured start answer, `available_commands_update`,
    /// `config_option_update` and answer to `session/set_config_option`
    /// reads with nothing unreadable.
    #[test]
    fn every_captured_list_reads_whole() {
        let mut counts = [0usize; 4];
        for (name, bytes) in CAPTURES {
            if name.starts_with("gemini") || name.starts_with("handwritten") {
                continue;
            }
            let mut sent: HashMap<String, String> = HashMap::new();
            for (direction, line) in capture_lines(bytes) {
                let Ok(line) = serde_json::from_slice::<Value>(line) else {
                    continue;
                };
                let id = line.get("id").map(Value::to_string).unwrap_or_default();
                if direction == "c>a" {
                    if let Some(method) = line["method"].as_str() {
                        sent.insert(id, method.to_owned());
                    }
                    continue;
                }
                if let Some(result) = line.get("result") {
                    match sent.get(&id).map(String::as_str) {
                        Some("session/new" | "session/load" | "session/resume") => {
                            let offered = start_options(result);
                            assert_eq!(offered.unreadable, 0, "{name}");
                            assert!(offered.options.len() >= 2, "{name}: {offered:?}");
                            counts[0] += 1;
                        }
                        Some("session/set_config_option") => {
                            let key = OptionKey::Config { id: "x".into() };
                            let offered = set_option_result(&key, result)
                                .unwrap_or_else(|e| panic!("{name}: {e:?}"))
                                .unwrap_or_else(|| panic!("{name}: no list"));
                            assert_eq!(offered.unreadable, 0, "{name}");
                            counts[3] += 1;
                        }
                        Some("session/set_mode" | "session/set_model") => {
                            assert_eq!(result, &json!({}), "{name}");
                            assert_eq!(set_option_result(&OptionKey::Modes, result), Ok(None));
                        }
                        Some(_) | None => {}
                    }
                }
                if line["method"] == "session/update" {
                    match session_update(line["params"].clone()).map(|update| update.update) {
                        Ok(Update::Commands { unreadable, .. }) => {
                            assert_eq!(unreadable, 0, "{name}");
                            counts[1] += 1;
                        }
                        Ok(Update::Options(offered)) => {
                            assert_eq!(offered.unreadable, 0, "{name}");
                            assert!(!offered.options.is_empty(), "{name}");
                            counts[2] += 1;
                        }
                        Ok(_) => {}
                        Err(e) => panic!("{name}: {e:?}"),
                    }
                }
            }
        }
        assert!(counts.iter().all(|count| *count > 0), "{counts:?}");
    }

    #[test]
    fn a_commands_update_reads_each_entry_its_hint_from_its_input() {
        let update = json!({"sessionUpdate": "available_commands_update", "availableCommands": [
            {"name": "compact", "description": "Compacts", "input": {"hint": "<instructions>"}},
            {"name": "review", "description": "Reviews", "input": null},
            {"name": "odd", "description": "Odd input", "input": {"other": 1}},
            {"name": 7, "description": "not a name"},
            {"name": "nodesc"},
            "not an object"]});
        let Ok(Update::Commands {
            commands,
            unreadable,
        }) = commands(&update)
        else {
            panic!("not commands");
        };
        assert_eq!(
            commands,
            [
                SlashCommand {
                    name: "compact".into(),
                    description: "Compacts".into(),
                    hint: Some("<instructions>".into()),
                    skill: None,
                    sets: None,
                    prefix: false,
                },
                SlashCommand {
                    name: "review".into(),
                    description: "Reviews".into(),
                    hint: None,
                    skill: None,
                    sets: None,
                    prefix: false,
                },
                SlashCommand {
                    name: "odd".into(),
                    description: "Odd input".into(),
                    hint: None,
                    skill: None,
                    sets: None,
                    prefix: false,
                },
            ]
        );
        assert_eq!(unreadable, 3);
        assert!(commands_of(json!({"sessionUpdate": "available_commands_update"})).is_err());
    }

    fn commands_of(update: Value) -> Result<Update, BadParams> {
        commands(&update)
    }

    /// The plan change a `session/update` of `update` decodes to.
    fn plan_of(update: Value) -> Result<PlanChange, BadParams> {
        let params = json!({"sessionId": "s1", "update": update});
        match session_update(params)?.update {
            Update::Plan(change) => Ok(change),
            other => panic!("not a plan: {other:?}"),
        }
    }

    fn medium(text: &str, status: ItemStatus) -> PlanItem {
        PlanItem { text: text.into(), status, priority: Priority::Medium }
    }

    // `agents-antigravity-steps` 1.

    /// The steps `update_steps`-shaped `update` carries, as the decoder reads them.
    fn steps_of(update: Value) -> Option<Vec<PlanItem>> {
        let params = json!({"sessionId": "s1", "update": update});
        match session_update(params).expect("decodes").update {
            Update::ToolCall(call) => call.detail.steps,
            Update::ToolChanged(change) => change.detail.steps,
            other => panic!("not a tool call: {other:?}"),
        }
    }

    fn steps_call(name: Value, steps: Value) -> Value {
        json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "name": name, "kind": "other",
            "title": "Run update_steps", "status": "in_progress", "rawInput": {"steps": steps}})
    }

    #[test]
    fn an_update_steps_call_reads_its_whole_list_by_structure() {
        let steps = json!([
            {"status": "in_progress", "title": "Read it"},
            {"status": "pending", "title": "Fix it"},
            {"status": "done", "title": "Run it"},
        ]);
        let want = Some(vec![
            medium("Read it", ItemStatus::InProgress),
            medium("Fix it", ItemStatus::Pending),
            medium("Run it", ItemStatus::Completed),
        ]);
        assert_eq!(steps_of(steps_call(json!("update_steps"), steps.clone())), want);
        let mut update = steps_call(json!("update_steps"), steps);
        update["sessionUpdate"] = json!("tool_call_update");
        assert_eq!(steps_of(update), want);
        assert_eq!(steps_of(steps_call(json!("update_steps"), json!([]))), Some(Vec::new()));
    }

    #[test]
    fn a_call_that_differs_in_any_way_has_no_steps() {
        let good = json!([{"status": "done", "title": "A"}]);
        // Not the name, however its title reads.
        assert_eq!(steps_of(steps_call(json!("update_step"), good.clone())), None);
        assert_eq!(steps_of(steps_call(json!(3), good.clone())), None);
        let mut titled = steps_call(json!("update_steps"), good.clone());
        titled.as_object_mut().unwrap().remove("name");
        assert_eq!(steps_of(titled), None);
        let mut other_title = steps_call(json!("read_file"), good);
        other_title["title"] = json!("Run update_steps");
        assert_eq!(steps_of(other_title), None);
        for odd in [
            json!([{"status": "blocked", "title": "A"}]),
            json!([{"status": "done", "title": "A"}, {"status": "Done", "title": "B"}]),
            json!([{"status": "done"}]),
            json!([{"status": "done", "title": ""}]),
            json!([{"status": "done", "title": "  "}]),
            json!([{"status": "done", "title": 4}]),
            json!([{"title": "A"}]),
            json!(["A"]),
            json!({"status": "done", "title": "A"}),
            json!("A"),
            json!(null),
        ] {
            assert_eq!(steps_of(steps_call(json!("update_steps"), odd.clone())), None, "{odd}");
        }
        let mut none = steps_call(json!("update_steps"), json!([]));
        none.as_object_mut().unwrap().remove("rawInput");
        assert_eq!(steps_of(none), None);
    }

    #[test]
    fn every_update_steps_call_of_the_capture_reads() {
        let log = include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.17-plan-multistep-advertised.log");
        let mut read = Vec::new();
        for decoded in decode_capture(log).1 {
            match decoded {
                Ok(Decoded::Update(Update::ToolCall(call))) if call.title == "Run update_steps" => read.push(call.detail.steps),
                Ok(Decoded::Update(Update::ToolChanged(change))) if change.title == Patch::Set("Run update_steps".into()) => {
                    read.push(change.detail.steps);
                }
                _ => {}
            }
        }
        assert_eq!(read.len(), 8);
        assert!(read.iter().all(|steps| steps.as_ref().is_some_and(|steps| !steps.is_empty())), "{read:?}");
        assert_eq!(read[0].as_ref().map(Vec::len), Some(3));
    }

    // agents-plans 2.1.

    #[test]
    fn v1s_plan_is_the_unnamed_checklist_and_with_no_entries_its_removal() {
        let change = plan_of(json!({"sessionUpdate": "plan", "entries": [
            {"content": "Read the test", "status": "completed", "priority": "medium"},
            {"content": "Fix it", "status": "in_progress", "priority": "high", "_meta": {"x": 1}},
            {"content": "Run the tests", "status": "pending", "priority": "low"},
            {"content": "Later", "status": "blocked", "priority": "urgent"},
            {"status": "pending", "priority": "low"},
            {"content": "x", "status": 3, "priority": "low"},
            {"content": "y", "status": "pending"},
        ]}))
        .unwrap();
        let PlanChange::Set { plan, unreadable } = change else { panic!("{change:?}") };
        assert_eq!((plan.id.as_str(), unreadable), ("", 3));
        assert_eq!(
            plan.body,
            PlanBody::Items {
                items: vec![
                    medium("Read the test", ItemStatus::Completed),
                    PlanItem { text: "Fix it".into(), status: ItemStatus::InProgress, priority: Priority::High },
                    PlanItem { text: "Run the tests".into(), status: ItemStatus::Pending, priority: Priority::Low },
                    PlanItem {
                        text: "Later".into(),
                        status: ItemStatus::Other { name: "blocked".into() },
                        priority: Priority::Other { name: "urgent".into() },
                    },
                ],
                omitted: 0,
            }
        );
        assert_eq!(
            plan_of(json!({"sessionUpdate": "plan", "entries": []})).unwrap(),
            PlanChange::Removed { id: String::new() }
        );
        assert!(plan_of(json!({"sessionUpdate": "plan"})).is_err());
        assert!(plan_of(json!({"sessionUpdate": "plan", "entries": {}})).is_err());
    }

    #[test]
    fn plan_update_reads_each_type_and_names_what_it_cant() {
        assert_eq!(
            plan_of(json!({"sessionUpdate": "plan_update", "plan": {"type": "items", "planId": "a",
                "entries": [{"content": "Fix it", "status": "cancelled", "priority": "medium"}]}}))
            .unwrap(),
            PlanChange::Set {
                plan: Plan {
                    id: "a".into(),
                    body: PlanBody::Items { items: vec![medium("Fix it", ItemStatus::Cancelled)], omitted: 0 },
                },
                unreadable: 0,
            }
        );
        let markdown = |path: Value| {
            plan_of(json!({"sessionUpdate": "plan_update", "plan": {"type": "markdown", "planId": "design",
                "content": "# Migration\nMove it.", "path": path}}))
            .unwrap()
        };
        let set = |path: Option<&str>| PlanChange::Set {
            plan: Plan {
                id: "design".into(),
                body: PlanBody::Markdown {
                    text: "# Migration\nMove it.".into(),
                    path: path.map(Into::into),
                    cut: false,
                },
            },
            unreadable: 0,
        };
        assert_eq!(markdown(json!("/p/PLAN.md")), set(Some("/p/PLAN.md")));
        assert_eq!(markdown(Value::Null), set(None));
        for (plan, what) in [
            (json!(null), "it has no plan"),
            (json!({"type": "items", "entries": []}), "it has no plan id"),
            (json!({"type": "items", "planId": "", "entries": []}), "it has no plan id"),
            (json!({"type": "items", "planId": "a"}), "it has no entries"),
            (json!({"type": "markdown", "planId": "a"}), "it has no text"),
            (json!({"planId": "a"}), "it has no type"),
            (json!({"type": "graph", "planId": "a"}), "its type \"graph\""),
        ] {
            assert_eq!(
                plan_of(json!({"sessionUpdate": "plan_update", "plan": plan})).unwrap(),
                PlanChange::Unreadable { what: what.into() },
                "{plan}"
            );
        }
    }

    #[test]
    fn plan_removed_names_its_plan() {
        assert_eq!(
            plan_of(json!({"sessionUpdate": "plan_removed", "planId": "a"})).unwrap(),
            PlanChange::Removed { id: "a".into() }
        );
        for update in [json!({"sessionUpdate": "plan_removed"}), json!({"sessionUpdate": "plan_removed", "planId": ""})] {
            assert_eq!(
                plan_of(update).unwrap(),
                PlanChange::Unreadable { what: "it has no plan id".into() }
            );
        }
    }

    #[test]
    fn config_options_read_flat_and_grouped_selects_and_booleans_item_by_item() {
        let list = json!([
            {"id": "model", "name": "Model", "description": "Which model", "category": "model",
             "type": "select", "currentValue": "opus", "options": [
                {"group": "anthropic", "name": "Anthropic", "options": [
                    {"value": "opus", "name": "Opus", "description": "Big"},
                    {"value": "sonnet", "name": "Sonnet"},
                    {"value": 3, "name": "bad choice"}]},
                {"value": "local", "name": "Local"}]},
            {"id": "fast", "name": "Fast", "type": "boolean", "currentValue": true},
            {"id": "speed", "name": "Speed", "category": "_speed", "type": "slider", "currentValue": 3},
            {"id": "nameless", "type": "boolean", "currentValue": true},
            {"id": "notbool", "name": "N", "type": "boolean", "currentValue": "yes"},
            {"id": "notype", "name": "N", "currentValue": true},
            {"id": "badcat", "name": "N", "category": 5, "type": "boolean", "currentValue": true},
            {"id": "cfg", "name": "Context", "category": "model_config", "type": "select",
             "currentValue": "1m", "options": [{"value": "1m", "name": "1M"}]}]);
        let offered = config_options(Some(&list));
        assert_eq!(option_ids(&offered), ["model", "fast", "cfg"]);
        // An unknown `type` is left out without a word.
        assert_eq!(offered.unreadable, 4);
        let model = &offered.options[0];
        assert_eq!(model.key, OptionKey::Config { id: "model".into() });
        assert_eq!(model.option.description.as_deref(), Some("Which model"));
        assert_eq!(
            model.option.kind,
            OptionControl::Select {
                current: "opus".into(),
                choices: vec![
                    OptionChoice {
                        value: "opus".into(),
                        name: "Opus".into(),
                        description: Some("Big".into()),
                        group: Some("Anthropic".into()),
                        efforts: None,
                        mode: None,
                    },
                    OptionChoice {
                        value: "sonnet".into(),
                        name: "Sonnet".into(),
                        description: None,
                        group: Some("Anthropic".into()),
                        efforts: None,
                        mode: None,
                    },
                    OptionChoice {
                        value: "local".into(),
                        name: "Local".into(),
                        description: None,
                        group: None,
                        efforts: None,
                        mode: None,
                    },
                ],
            }
        );
        assert_eq!(offered.options[1].option.kind, OptionControl::Toggle { on: true });
        // No category is one of no name.
        assert_eq!(
            offered.options[1].option.category,
            OptionCategory::Other {
                name: String::new()
            }
        );
        assert_eq!(offered.options[2].option.category, OptionCategory::ModelConfig);
        assert_eq!(config_options(Some(&json!({"a": 1}))).unreadable, 1);
        assert_eq!(config_options(None), Offered::default());
        assert_eq!(config_options(Some(&Value::Null)), Offered::default());
    }

    #[test]
    fn modes_and_the_model_list_make_one_option_each_unless_a_config_option_is_one() {
        let modes = json!({"currentModeId": "default", "availableModes": [
            {"id": "default", "name": "Default"}, {"id": "plan", "name": "Plan", "description": "Plans"}]});
        let models = json!({"currentModelId": "sonnet", "availableModels": [
            {"modelId": "opus", "name": "Opus"}, {"modelId": "sonnet", "name": "Sonnet"}]});
        // claude-code-acp's shape: modes and the model list alone.
        let offered = start_options(&json!({"sessionId": "s", "modes": modes, "models": models}));
        assert_eq!(option_ids(&offered), ["mode", "model"]);
        assert_eq!(offered.options[0].key, OptionKey::Modes);
        assert_eq!(offered.options[0].option.name, "Mode");
        assert_eq!(offered.options[0].option.category, OptionCategory::Mode);
        assert_eq!(offered.options[1].key, OptionKey::Models);
        assert!(matches!(
            &offered.options[1].option.kind,
            OptionControl::Select { current, choices } if current == "sonnet" && choices.len() == 2
        ));
        // Both offered: the config options stand alone.
        let offered = start_options(&json!({"modes": modes, "models": models, "configOptions": [
            select("mode", "mode", "default", &["default", "plan"]),
            select("model", "model", "opus", &["opus"])]}));
        assert_eq!(option_ids(&offered), ["mode", "model"]);
        assert!(offered.options.iter().all(|o| matches!(o.key, OptionKey::Config { .. })));
        // A config option of another category taking the id: `mode'`.
        let offered = start_options(&json!({"modes": modes, "configOptions": [
            select("mode", "thought_level", "low", &["low", "high"])]}));
        assert_eq!(option_ids(&offered), ["mode", "mode'"]);
        assert_eq!(offered.options[1].key, OptionKey::Modes);
        // A model list of the wrong shape is left out, uncounted.
        for models in [
            json!([1, 2]),
            json!({"currentModelId": 1, "availableModels": []}),
            json!({"currentModelId": "a", "availableModels": "all"}),
            json!({"currentModelId": "a", "availableModels": [{"id": "a", "name": "A"}]}),
        ] {
            let offered = start_options(&json!({"models": models}));
            assert_eq!(offered, Offered::default(), "{models}");
        }
    }

    #[test]
    fn a_mode_update_is_keyed_to_the_modes_and_a_set_answer_read_by_key() {
        let update = json!({"sessionId": "s", "update": {"sessionUpdate": "current_mode_update", "currentModeId": "plan"}});
        assert_eq!(
            session_update(update).map(|update| update.update),
            Ok(Update::Current {
                key: OptionKey::Modes,
                value: "plan".into()
            })
        );
        let bad = json!({"sessionId": "s", "update": {"sessionUpdate": "current_mode_update"}});
        assert!(session_update(bad).is_err());
        let bad = json!({"sessionId": "s", "update": {"sessionUpdate": "config_option_update"}});
        assert!(session_update(bad).is_err());
        let config = OptionKey::Config { id: "model".into() };
        let answer = json!({"configOptions": [select("model", "model", "opus", &["opus"])]});
        assert_eq!(
            set_option_result(&config, &answer).map(|offered| offered.map(|o| o.options.len())),
            Ok(Some(1))
        );
        assert!(set_option_result(&config, &json!({})).is_err());
        assert_eq!(set_option_result(&OptionKey::Models, &json!(null)), Ok(None));
    }

    #[test]
    fn a_config_list_keeps_the_options_made_from_modes_until_it_covers_them() {
        let modes = json!({"currentModeId": "default", "availableModes": [{"id": "default", "name": "Default"}]});
        let held = start_options(&json!({"modes": modes, "configOptions": [select("model", "model", "a", &["a"])]}));
        assert_eq!(option_ids(&held), ["model", "mode"]);
        let update = config_options(Some(&json!([select("model", "model", "b", &["a", "b"])])));
        let merged = merge_options(&held.options, update);
        assert_eq!(option_ids(&merged), ["model", "mode"]);
        // A config option now named `mode`, of another category: the kept
        // one moves aside.
        let update = config_options(Some(&json!([select("mode", "other", "x", &["x"])])));
        assert_eq!(option_ids(&merge_options(&held.options, update)), ["mode", "mode'"]);
        // One of category mode replaces it.
        let update = config_options(Some(&json!([select("m", "mode", "x", &["x"])])));
        assert_eq!(option_ids(&merge_options(&held.options, update)), ["m"]);
    }

    #[test]
    fn every_line_of_the_real_agents_captures_decodes() {
        let mut lines = 0;
        for (name, bytes) in CAPTURES {
            if name.starts_with("gemini") || name.starts_with("handwritten") {
                continue;
            }
            let (count, decoded) = decode_capture(bytes);
            lines += count;
            let mut kinds = (0, 0, 0, 0);
            for line in &decoded {
                match line {
                    Ok(Decoded::Bad(why)) => panic!("{name}: {why}"),
                    Err(malformed) => panic!("{name}: {malformed:?}"),
                    Ok(Decoded::Initialized(init)) => {
                        assert_eq!(init.protocol_version, 1, "{name}");
                        assert!(init.agent.is_some(), "{name}: no agentInfo");
                        kinds.0 += 1;
                    }
                    Ok(Decoded::NewSession) => kinds.1 += 1,
                    Ok(Decoded::Stopped(stop)) => {
                        assert!(
                            matches!(stop, StopReason::EndTurn | StopReason::Cancelled),
                            "{name}: {stop:?}"
                        );
                        kinds.2 += 1;
                    }
                    Ok(Decoded::Permission(request)) => {
                        assert!(
                            request
                                .options
                                .iter()
                                .all(|o| matches!(o.kind, OptionKind::Known(_))),
                            "{name}: {request:?}"
                        );
                        assert!(matches!(request.call, RequestedCall::Read(_)), "{name}: {request:?}");
                        kinds.3 += 1;
                    }
                    Ok(Decoded::Update(_) | Decoded::Elicitation(_) | Decoded::NotBrindles | Decoded::Ignored) => {}
                }
            }
            assert_eq!((kinds.0, kinds.1, kinds.2), (1, 1, 1), "{name}");
            // The edit-run captures: Antigravity asks for the edit and the
            // command, Claude for the edit alone, Codex for neither.
            let asks = match name {
                n if n.ends_with("-auto") || n.ends_with("-trusted-workspace") => 0,
                n if n.starts_with("antigravity") && n.contains("-edit-run") => 2,
                n if n.starts_with("codex") && n.contains("-edit-run") => 0,
                _ => 1,
            };
            assert_eq!(kinds.3, asks, "{name}: permission requests");
        }
        assert_eq!(lines, 310 + 323);
    }

    /// What each captured agent's `initialize` offers for continuing a
    /// conversation: Copilot only `session/load`, the others both.
    #[test]
    fn the_captured_agents_offer_load_and_resume_but_copilot_only_load() {
        let mut offers = Vec::new();
        for (name, bytes) in CAPTURES {
            for line in decode_capture(bytes).1.into_iter().flatten() {
                if let Decoded::Initialized(init) = line {
                    offers.push((name, init.continuation));
                }
            }
        }
        assert_eq!(
            offers,
            [
                ("antigravity-1.5.16-reject", Continuation::ResumeAndLoad),
                (
                    "antigravity-1.5.16-trusted-workspace",
                    Continuation::ResumeAndLoad
                ),
                ("claude-agent-acp-0.112.0-auto", Continuation::ResumeAndLoad),
                (
                    "claude-agent-acp-0.112.0-haiku-reject",
                    Continuation::ResumeAndLoad
                ),
                (
                    "claude-agent-acp-0.112.0-reject",
                    Continuation::ResumeAndLoad
                ),
                ("claude-code-acp-0.16.2-reject", Continuation::ResumeAndLoad),
                ("codex-acp-2.12.0-reject", Continuation::ResumeAndLoad),
                ("copilot-1.0.115-reject", Continuation::Load),
                ("antigravity-1.5.16-edit-run", Continuation::ResumeAndLoad),
                (
                    "antigravity-1.5.16-edit-run-terminal",
                    Continuation::ResumeAndLoad
                ),
                (
                    "claude-agent-acp-0.112.0-edit-run",
                    Continuation::ResumeAndLoad
                ),
                (
                    "claude-agent-acp-0.112.0-edit-run-terminal",
                    Continuation::ResumeAndLoad
                ),
                ("codex-acp-2.12.0-edit-run", Continuation::ResumeAndLoad),
                (
                    "codex-acp-2.12.0-edit-run-terminal",
                    Continuation::ResumeAndLoad
                ),
            ]
        );
    }

    /// Hand-written capabilities no captured agent sent: resume alone,
    /// neither, and malformed ones, which read as not offered.
    #[test]
    fn initialize_reads_load_and_resume_and_a_malformed_one_as_not_offered() {
        let offer = |capabilities: Value| {
            initialize_result(json!({"protocolVersion": 1, "agentCapabilities": capabilities}))
                .map(|init| init.continuation)
        };
        assert_eq!(
            offer(json!({"sessionCapabilities": {"resume": {}}})),
            Ok(Continuation::Resume)
        );
        assert_eq!(
            offer(json!({"loadSession": false, "sessionCapabilities": {"list": {}}})),
            Ok(Continuation::Neither)
        );
        assert_eq!(offer(json!({})), Ok(Continuation::Neither));
        assert_eq!(
            offer(json!({"loadSession": true, "sessionCapabilities": {"resume": null}})),
            Ok(Continuation::Load)
        );
        assert_eq!(
            offer(json!({"loadSession": "yes", "sessionCapabilities": {"resume": 7}})),
            Ok(Continuation::Neither)
        );
        assert_eq!(
            offer(json!({"loadSession": true, "sessionCapabilities": "all"})),
            Ok(Continuation::Load)
        );
        assert_eq!(
            initialize_result(json!({"protocolVersion": 1})).map(|init| init.continuation),
            Ok(Continuation::Neither)
        );
    }

    // agents-login 3.1: the login methods.

    /// The captures made with `clientCapabilities.auth.terminal: true`
    /// (`agents-login` task 1.1).
    const AUTH_CAPTURES: [(&str, &[u8]); 4] = [
        (
            "antigravity-1.5.16-auth-terminal",
            include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.16-auth-terminal.log"),
        ),
        (
            "claude-code-acp-0.16.2-auth-terminal",
            include_bytes!("../../../tests/fixtures/acp/claude-code-acp-0.16.2-auth-terminal.log"),
        ),
        (
            "codex-acp-2.12.0-auth-terminal",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.0-auth-terminal.log"),
        ),
        (
            "copilot-1.0.115-auth-terminal",
            include_bytes!("../../../tests/fixtures/acp/copilot-1.0.115-auth-terminal.log"),
        ),
    ];

    /// The captures of a prompt with an attachment (`agents-prompt-context`
    /// task 1.1, on Windows): `-link` a `resource_link` to a kept file,
    /// `-no-dirs` the same with `additionalDirectories` taken out of
    /// `session/new` before the agent read it, `-embedded` a `resource`.
    const ATTACH_CAPTURES: [(&str, &[u8]); 11] = [
        (
            "agy-1.5.17-attach-embedded",
            include_bytes!("../../../tests/fixtures/acp/agy-1.5.17-attach-embedded.log"),
        ),
        (
            "agy-1.5.17-attach-link",
            include_bytes!("../../../tests/fixtures/acp/agy-1.5.17-attach-link.log"),
        ),
        (
            "agy-1.5.17-attach-no-dirs",
            include_bytes!("../../../tests/fixtures/acp/agy-1.5.17-attach-no-dirs.log"),
        ),
        (
            "claude-agent-acp-0.113.0-attach-embedded",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.113.0-attach-embedded.log"),
        ),
        (
            "claude-agent-acp-0.113.0-attach-link",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.113.0-attach-link.log"),
        ),
        (
            "claude-agent-acp-0.113.0-attach-no-dirs",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.113.0-attach-no-dirs.log"),
        ),
        (
            "codex-acp-2.12.1-attach-embedded",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.1-attach-embedded.log"),
        ),
        (
            "codex-acp-2.12.1-attach-link",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.1-attach-link.log"),
        ),
        (
            "codex-acp-2.12.1-attach-no-dirs",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.1-attach-no-dirs.log"),
        ),
        (
            "copilot-1.0.117-attach-embedded",
            include_bytes!("../../../tests/fixtures/acp/copilot-1.0.117-attach-embedded.log"),
        ),
        (
            "copilot-1.0.117-attach-link",
            include_bytes!("../../../tests/fixtures/acp/copilot-1.0.117-attach-link.log"),
        ),
    ];

    /// Every line of the attachment captures decodes: one start, one turn
    /// that ended, no permission asked (none of the four asked to read the
    /// kept file, named directory or not). What Brindle sent is the wire
    /// shape the change promises: the directory named in `session/new` to
    /// an agent that takes more directories (but not on a `-no-dirs` run,
    /// whose wrapper took it out), and the attachment as a `resource_link`
    /// to a `file:` URI, or embedded as a `resource` with that URI.
    #[test]
    fn every_line_of_the_attachment_captures_decodes_and_sent_the_promised_parts() {
        for (name, bytes) in ATTACH_CAPTURES {
            let (_, decoded) = decode_capture(bytes);
            let mut kinds = (0, 0, 0);
            for line in &decoded {
                match line {
                    Ok(Decoded::Bad(why)) => panic!("{name}: {why}"),
                    Err(malformed) => panic!("{name}: {malformed:?}"),
                    Ok(Decoded::Initialized(init)) => {
                        assert_eq!(init.protocol_version, 1, "{name}");
                        assert!(init.agent.is_some(), "{name}: no agentInfo");
                        kinds.0 += 1;
                    }
                    Ok(Decoded::NewSession) => kinds.1 += 1,
                    Ok(Decoded::Stopped(stop)) => {
                        assert_eq!(*stop, StopReason::EndTurn, "{name}");
                        kinds.2 += 1;
                    }
                    Ok(Decoded::Permission(request)) => panic!("{name}: {request:?}"),
                    Ok(Decoded::Update(_) | Decoded::Elicitation(_) | Decoded::NotBrindles | Decoded::Ignored) => {}
                }
            }
            assert_eq!(kinds, (1, 1, 1), "{name}");

            let sent: Vec<(String, Value)> = capture_lines(bytes)
                .into_iter()
                .filter(|(direction, _)| *direction == "c>a")
                .filter_map(|(_, line)| match decode(line) {
                    Ok(Message::Request { method, params, .. }) => Some((method, params)),
                    Ok(_) | Err(_) => None,
                })
                .collect();
            let params = |method: &str| {
                sent.iter()
                    .find(|(m, _)| m == method)
                    .map(|(_, params)| params.clone())
                    .unwrap_or_else(|| panic!("{name}: no {method}"))
            };
            let named = params("session/new").get("additionalDirectories").cloned();
            let names_it = !name.starts_with("copilot") && !name.ends_with("-no-dirs");
            assert_eq!(named.is_some(), names_it, "{name}: {named:?}");
            if let Some(Value::Array(dirs)) = &named {
                assert_eq!(dirs.len(), 1, "{name}");
                assert!(dirs[0].as_str().is_some_and(|d| d.contains("attachments")), "{name}");
            }
            let prompt = params("session/prompt");
            let parts = prompt["prompt"].as_array().cloned().unwrap_or_default();
            assert_eq!(parts.len(), 2, "{name}");
            assert_eq!(parts[0]["type"], "text", "{name}");
            let uri = if name.ends_with("-embedded") {
                assert_eq!(parts[1]["type"], "resource", "{name}");
                assert_eq!(parts[1]["resource"]["mimeType"], "text/plain", "{name}");
                assert_eq!(parts[1]["resource"]["text"], "1\n2\n3\n4\n5\n6\n7\n8\n9\n10", "{name}");
                parts[1]["resource"]["uri"].clone()
            } else {
                assert_eq!(parts[1]["type"], "resource_link", "{name}");
                assert_eq!(parts[1]["name"], "1..20000", "{name}");
                parts[1]["uri"].clone()
            };
            let uri = uri.as_str().unwrap_or_default().to_string();
            assert!(uri.starts_with("file:///C:/") && uri.contains("/attachments/"), "{name}: {uri}");
        }
    }

    /// The result of each answered `initialize` in a capture.
    fn initialize_answers(bytes: &[u8]) -> Vec<Value> {
        let mut asked = Vec::new();
        let mut answers = Vec::new();
        for (direction, line) in capture_lines(bytes) {
            match decode(line) {
                Ok(Message::Request { id, method, .. })
                    if direction == "c>a" && method == "initialize" =>
                {
                    asked.push(id.encode());
                }
                Ok(Message::Response { id, result }) if asked.contains(&id.encode()) => {
                    answers.push(result);
                }
                Ok(_) | Err(_) => {}
            }
        }
        answers
    }

    fn agent_method(id: &str, name: &str, description: Option<&str>) -> LoginMethod {
        LoginMethod {
            id: id.into(),
            name: name.into(),
            description: description.map(Into::into),
            kind: LoginKind::Agent,
        }
    }

    fn ids(methods: &Methods) -> Vec<&str> {
        methods.methods.iter().map(|m| m.id.as_str()).collect()
    }

    #[test]
    fn every_captured_initialize_answer_gives_its_agents_methods() {
        let antigravity = [
            "oauth-personal",
            "oauth-business",
            "gemini-api-key",
            "agent-platform",
        ];
        // The captures answering an `initialize` that offered
        // `auth.terminal`: the later ones.
        let offered_terminal = |n: &str| {
            n.ends_with("-auth-terminal") || n.contains("-edit-run") || n.contains("-attach-")
        };
        // Antigravity's adapter calls itself `agy` from 1.5.17.
        let is_antigravity = |n: &str| n.starts_with("antigravity") || n.starts_with("agy");
        let mut seen = Vec::new();
        for (name, bytes) in CAPTURES
            .iter()
            .chain(AUTH_CAPTURES.iter())
            .chain(ATTACH_CAPTURES.iter())
        {
            for answer in initialize_answers(bytes) {
                // Every capture but the terminal one: the same with or
                // without auth.terminal, and nothing left out.
                for advertised in [true, false] {
                    let read = auth_methods(&answer, advertised);
                    let expected: Vec<&str> = match *name {
                        n if is_antigravity(n) && offered_terminal(n) && advertised => {
                            antigravity
                                .iter()
                                .copied()
                                .chain(["terminal-login"])
                                .collect()
                        }
                        n if is_antigravity(n) => antigravity.to_vec(),
                        // 0.112's two terminal logins, offered to the later
                        // `initialize` only, and 0.113's.
                        n if n.starts_with("claude-agent-acp") && offered_terminal(n) && advertised => {
                            vec!["claude-ai-login", "console-login"]
                        }
                        n if n.starts_with("claude-agent-acp") => Vec::new(),
                        n if n.starts_with("claude-code-acp") => vec!["claude-login"],
                        n if n.starts_with("codex") => vec!["api-key", "chat-gpt"],
                        n if n.starts_with("copilot") => vec!["copilot-login"],
                        n => panic!("{n}: an initialize answer this test doesn't expect"),
                    };
                    assert_eq!(ids(&read), expected, "{name} ({advertised})");
                    let dropped = match *name {
                        _ if advertised => 0,
                        n if is_antigravity(n) && offered_terminal(n) => 1,
                        n if n.starts_with("claude-agent-acp") && offered_terminal(n) => 2,
                        _ => 0,
                    };
                    assert_eq!(
                        (read.dropped, read.cut),
                        (dropped, 0),
                        "{name} ({advertised})"
                    );
                    // `initialize` itself still reads.
                    assert!(initialize_result(answer.clone()).is_ok(), "{name}");
                }
                seen.push(*name);
            }
        }
        assert_eq!(seen.len(), 18 + 11, "{seen:?}");
    }

    /// Design facts of `agents-prompt-context`: every captured agent takes
    /// embedded context; Claude, Codex and Antigravity take more
    /// directories, Copilot doesn't.
    #[test]
    fn every_captured_initialize_answer_gives_its_prompt_support_and_directories() {
        let mut seen = 0;
        for (name, bytes) in CAPTURES
            .iter()
            .chain(AUTH_CAPTURES.iter())
            .chain(ATTACH_CAPTURES.iter())
        {
            for answer in initialize_answers(bytes) {
                let read = initialize_result(answer).unwrap();
                assert!(read.prompts.embedded, "{name}");
                let directories = match *name {
                    n if n.starts_with("copilot") => false,
                    // The old Claude adapter predates the capability.
                    n if n.starts_with("claude-code-acp") => read.directories,
                    _ => true,
                };
                assert_eq!(read.directories, directories, "{name}");
                seen += 1;
            }
        }
        assert_eq!(seen, 18 + 11);
        let read = |capabilities: Value| {
            initialize_result(json!({"protocolVersion": 1, "agentCapabilities": capabilities})).unwrap()
        };
        assert_eq!(read(json!({})).prompts, PromptSupport::default());
        assert!(!read(json!({})).directories);
        assert_eq!(
            read(json!({"promptCapabilities": {"embeddedContext": true, "image": true}})).prompts,
            PromptSupport { embedded: true, images: true }
        );
        // A malformed capability reads as not offered.
        assert_eq!(read(json!({"promptCapabilities": {"embeddedContext": "yes"}})).prompts, PromptSupport::default());
        assert_eq!(read(json!({"promptCapabilities": 3})).prompts, PromptSupport::default());
        assert!(read(json!({"sessionCapabilities": {"additionalDirectories": {}}})).directories);
        assert!(!read(json!({"sessionCapabilities": {"additionalDirectories": 4}})).directories);
    }

    #[test]
    fn the_captured_methods_are_agent_methods_but_antigravitys_terminal_login() {
        let answer = |bytes| initialize_answers(bytes).remove(0);
        let read = auth_methods(&answer(AUTH_CAPTURES[0].1), true);
        assert_eq!(
            read.methods.last(),
            Some(&LoginMethod {
                id: "terminal-login".into(),
                name: "Log in from the terminal".into(),
                description: Some(
                    "Log in with your Google account by pasting a code in a terminal; works over SSH"
                        .into()
                ),
                kind: LoginKind::Terminal {
                    args: vec!["--login".into()],
                    env: BTreeMap::new(),
                },
            })
        );
        // Copilot's `_meta.terminal-auth` is never read: an agent method.
        let read = auth_methods(&answer(AUTH_CAPTURES[3].1), true);
        assert_eq!(
            read.methods,
            [agent_method(
                "copilot-login",
                "Log in with Copilot CLI",
                Some("Run `copilot login` in the terminal")
            )]
        );
        // Codex's `_meta.api-key` likewise.
        let read = auth_methods(&answer(AUTH_CAPTURES[2].1), true);
        assert_eq!(
            read.methods,
            [
                agent_method("api-key", "API Key", Some("Use an API key to authenticate")),
                agent_method("chat-gpt", "ChatGPT", Some("Use ChatGPT to authenticate")),
            ]
        );
    }

    #[test]
    fn a_method_of_another_type_or_malformed_is_left_out_and_counted() {
        let read = auth_methods(
            &json!({"authMethods": [
                {"id": "env", "name": "Env", "type": "env_var", "vars": [{"name": "KEY"}]},
                {"id": "plain", "name": "Plain"},
                {"name": "No id"},
                {"id": 7, "name": "Number id"},
                {"id": "", "name": "Empty id"},
                {"id": "a\u{1b}b", "name": "Escape in its id"},
                {"id": "no-name"},
                {"id": "typed", "name": "Typed", "type": 1},
                {"id": "described", "name": "Described", "description": ["x"]},
                {"id": "agent", "name": "Agent", "type": "agent", "description": null},
                "a string",
            ]}),
            true,
        );
        assert_eq!(
            read.methods,
            [
                agent_method("plain", "Plain", None),
                agent_method("agent", "Agent", None)
            ]
        );
        assert_eq!((read.dropped, read.cut), (9, 0));
        // None, or null, is no methods; anything else not a list, one
        // left out.
        assert_eq!(auth_methods(&json!({}), true), Methods::default());
        assert_eq!(
            auth_methods(&json!({"authMethods": null}), true),
            Methods::default()
        );
        assert_eq!(
            auth_methods(&json!({"authMethods": {"id": "x"}}), true).dropped,
            1
        );
        // `initialize` reads whatever the methods are.
        assert!(
            initialize_result(json!({"protocolVersion": 1, "authMethods": [{"type": 1}, 3]}))
                .is_ok()
        );
    }

    #[test]
    fn past_16_methods_the_rest_are_left_out() {
        let methods: Vec<Value> = (0..17)
            .map(|n| json!({"id": format!("m{n}"), "name": format!("Method {n}")}))
            .collect();
        let read = auth_methods(&json!({ "authMethods": methods }), true);
        assert_eq!(read.methods.len(), MAX_LOGIN_METHODS);
        assert_eq!(read.methods.last().map(|m| m.id.as_str()), Some("m15"));
        assert_eq!(read.dropped, 1);
    }

    #[test]
    fn an_over_long_description_is_cut_at_a_character_and_an_over_long_id_or_name_left_out() {
        let long = "é".repeat(MAX_LOGIN_DESCRIPTION);
        let read = auth_methods(
            &json!({"authMethods": [
                {"id": "a", "name": "A", "description": long},
                {"id": "x".repeat(MAX_LOGIN_ID + 1), "name": "Long id"},
                {"id": "b", "name": "n".repeat(MAX_LOGIN_ID + 1)},
                {"id": "x".repeat(MAX_LOGIN_ID), "name": "n".repeat(MAX_LOGIN_ID)},
            ]}),
            true,
        );
        assert_eq!(read.methods.len(), 2);
        let description = read.methods[0].description.as_deref().unwrap_or_default();
        assert_eq!(description.len(), MAX_LOGIN_DESCRIPTION);
        assert!(description.chars().all(|c| c == 'é'));
        assert_eq!((read.dropped, read.cut), (2, 1));
    }

    #[test]
    fn methods_past_their_total_length_are_left_out_so_their_event_fits_a_frame() {
        // About 96 KiB each: two fit, the third doesn't.
        let big = |n: usize| {
            json!({"id": format!("t{n}"), "name": "T", "type": "terminal",
                   "args": vec!["a".repeat(MAX_LOGIN_ARG); 24]})
        };
        let mut methods: Vec<Value> = (0..MAX_LOGIN_METHODS - 1).map(big).collect();
        methods.push(json!({"id": "small", "name": "Small"}));
        let read = auth_methods(&json!({ "authMethods": methods }), true);
        assert_eq!(ids(&read), ["t0", "t1", "small"]);
        assert_eq!(read.dropped, MAX_LOGIN_METHODS - 3);
        let len = serde_json::to_vec(&read.methods).map_or(usize::MAX, |bytes| bytes.len());
        assert!(len <= MAX_LOGIN_METHODS_LEN + 16, "{len}");
        // At the most a terminal method can be on its own, it is left out
        // too: past the total by itself.
        let env: Map<String, Value> = (0..MAX_LOGIN_ARGS)
            .map(|k| (format!("K{k}"), json!("v".repeat(MAX_LOGIN_ARG))))
            .collect();
        let largest = json!({"id": "x", "name": "X", "type": "terminal",
                             "args": vec!["a".repeat(MAX_LOGIN_ARG); MAX_LOGIN_ARGS], "env": env});
        let read = auth_methods(&json!({ "authMethods": [largest] }), true);
        assert_eq!((read.methods.len(), read.dropped), (0, 1));
    }

    #[test]
    fn a_terminal_method_is_kept_only_when_brindle_advertised_auth_terminal() {
        let answer = json!({"authMethods": [
            {"id": "cli-login", "name": "CLI", "type": "terminal", "args": ["login"], "env": {"LOGIN_MODE": "device", "B": ""}},
            {"id": "bare", "name": "Bare", "type": "terminal"},
            {"id": "nulls", "name": "Nulls", "type": "terminal", "args": null, "env": null},
        ]});
        let read = auth_methods(&answer, true);
        let terminal = |id: &str, name: &str, args: &[&str], env: &[(&str, &str)]| LoginMethod {
            id: id.into(),
            name: name.into(),
            description: None,
            kind: LoginKind::Terminal {
                args: args.iter().map(|a| (*a).into()).collect(),
                env: env
                    .iter()
                    .map(|(k, v)| ((*k).into(), (*v).into()))
                    .collect(),
            },
        };
        assert_eq!(
            read.methods,
            [
                terminal(
                    "cli-login",
                    "CLI",
                    &["login"],
                    &[("B", ""), ("LOGIN_MODE", "device")]
                ),
                terminal("bare", "Bare", &[], &[]),
                terminal("nulls", "Nulls", &[], &[]),
            ]
        );
        assert_eq!(read.dropped, 0);
        let read = auth_methods(&answer, false);
        assert!(read.methods.is_empty());
        assert_eq!(read.dropped, 3);
    }

    #[test]
    fn a_terminal_method_with_malformed_or_over_long_args_or_env_is_left_out() {
        let many: Vec<String> = (0..=MAX_LOGIN_ARGS).map(|n| n.to_string()).collect();
        let many_env: Map<String, Value> = (0..=MAX_LOGIN_ARGS)
            .map(|n| (format!("K{n}"), json!("v")))
            .collect();
        let long = "a".repeat(MAX_LOGIN_ARG + 1);
        let bad = [
            json!({"args": ["auth", "--port", 8123]}),
            json!({"args": "login"}),
            json!({"args": ["log\nin"]}),
            json!({"args": [long]}),
            json!({"args": many}),
            json!({"env": {"DEBUG": 1}}),
            json!({"env": ["A=1"]}),
            json!({"env": {"": "x"}}),
            json!({"env": {"A=B": "x"}}),
            json!({"env": {"A": "x\u{0}"}}),
            json!({"env": {"A": long}}),
            json!({"env": many_env}),
        ];
        for fields in bad {
            let mut method = json!({"id": "t", "name": "T", "type": "terminal"});
            for (key, value) in fields.as_object().into_iter().flatten() {
                method[key] = value.clone();
            }
            let read = auth_methods(&json!({ "authMethods": [method] }), true);
            assert_eq!((read.methods.len(), read.dropped), (0, 1), "{fields}");
        }
        // At the bounds, kept.
        let at: Vec<String> = (0..MAX_LOGIN_ARGS)
            .map(|_| "a".repeat(MAX_LOGIN_ARG))
            .collect();
        let read = auth_methods(
            &json!({"authMethods": [{"id": "t", "name": "T", "type": "terminal", "args": at}]}),
            true,
        );
        assert_eq!(read.methods.len(), 1);
    }

    #[test]
    fn resume_and_load_results_are_objects_or_null() {
        for result in [
            json!({}),
            json!({"modes": null}),
            json!({"configOptions": [1]}),
            Value::Null,
        ] {
            assert_eq!(resume_result(result.clone()), Ok(()), "{result}");
            assert_eq!(load_result(result.clone()), Ok(()), "{result}");
        }
        for result in [json!("ok"), json!(7), json!(true)] {
            assert!(resume_result(result.clone()).is_err(), "{result}");
            assert!(load_result(result.clone()).is_err(), "{result}");
        }
    }

    #[test]
    fn the_captured_agents_send_every_kind_the_reducer_reads() {
        let mut seen = Vec::new();
        for (_, bytes) in &CAPTURES[..8] {
            for line in decode_capture(bytes).1.into_iter().flatten() {
                if let Decoded::Update(update) = line {
                    seen.push(match update {
                        Update::UserChunk { .. } => "user",
                        Update::AgentChunk { content: Content::Text(_), .. } => "agent text",
                        Update::AgentChunk { content: Content::Other(_), .. } => "agent other",
                        Update::AgentChunk { content: Content::Link { .. }, .. } => "agent link",
                        Update::ThoughtChunk { .. } => "thought",
                        Update::Cursor(_) => "cursor",
                        Update::ToolCall(_) => "tool call",
                        Update::ToolChanged(_) => "tool changed",
                        Update::SessionInfo { .. } => "session info",
                        Update::Commands { .. } => "commands",
                        Update::Options(_) => "options",
                        Update::Current { .. } => "current",
                        Update::Usage(_) => "usage",
                        Update::Plan(_) => "plan",
                        Update::Compaction(_) => "compaction",
                        Update::CompactionChunk { .. } => "compaction chunk",
                        Update::Suggested { .. } => "suggested",
                        Update::SubagentSpawned(_)
                        | Update::SubagentState { .. }
                        | Update::TaskSpawned(_)
                        | Update::TaskProgress(_)
                        | Update::TaskState { .. }
                        | Update::Unreadable { .. } => "background",
                        Update::Notice(_) => "notice",
                        Update::Ignored { .. } => "ignored",
                    });
                }
            }
        }
        for kind in [
            "agent text",
            "thought",
            "tool call",
            "tool changed",
            "session info",
            "commands",
            // `usage_update` was the only kind of theirs ignored, until
            // `agents-session-info`.
            "usage",
        ] {
            assert!(seen.contains(&kind), "{kind}");
        }
    }

    /// `agents-session-info`'s captures (its capture requests 1 and 2):
    /// `session/set_title` on Claude 0.113 and Codex 2.12.1, and three
    /// turns' usage, cost and session info on all four agents.
    const INFO_CAPTURES: [(&str, &[u8]); 6] = [
        (
            "agy-1.5.17-usage-cost",
            include_bytes!("../../../tests/fixtures/acp/agy-1.5.17-usage-cost.log"),
        ),
        (
            "claude-agent-acp-0.113.0-set-title",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.113.0-set-title.log"),
        ),
        (
            "claude-agent-acp-0.113.0-usage-cost",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.113.0-usage-cost.log"),
        ),
        (
            "codex-acp-2.12.1-set-title",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.1-set-title.log"),
        ),
        (
            "codex-acp-2.12.1-usage-cost",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.1-usage-cost.log"),
        ),
        (
            "copilot-1.0.117-usage-cost",
            include_bytes!("../../../tests/fixtures/acp/copilot-1.0.117-usage-cost.log"),
        ),
    ];

    /// What a decoded `session_info_update` or `usage_update` says, written
    /// back as the update's keys; `None` for any other update.
    fn said(update: &Update) -> Option<Map<String, Value>> {
        fn put(map: &mut Map<String, Value>, key: &str, patch: Patch<Value>) {
            match patch {
                Patch::Keep => {}
                Patch::Clear => {
                    map.insert(key.into(), Value::Null);
                }
                Patch::Set(value) => {
                    map.insert(key.into(), value);
                }
            }
        }
        match update {
            Update::SessionInfo(info) => {
                let mut map = info.rest.clone();
                put(&mut map, "title", info.title.clone().map(Value::String));
                put(&mut map, "updatedAt", info.updated_at.clone().map(Value::String));
                Some(map)
            }
            Update::Usage(usage) => {
                let mut map = usage.rest.clone();
                map.insert("used".into(), json!(usage.usage.used));
                map.insert("size".into(), json!(usage.usage.size));
                let cost = usage
                    .cost
                    .clone()
                    .map(|cost| json!({"amount": cost.amount, "currency": cost.currency}));
                put(&mut map, "cost", cost);
                Some(map)
            }
            Update::UserChunk { .. }
            | Update::AgentChunk { .. }
            | Update::ThoughtChunk { .. }
            | Update::Cursor(_)
            | Update::ToolCall(_)
            | Update::ToolChanged(_)
            | Update::Commands { .. }
            | Update::Options(_)
            | Update::Current { .. }
            | Update::Plan(_)
            | Update::Compaction(_)
            | Update::CompactionChunk { .. }
            | Update::Suggested { .. }
            | Update::SubagentSpawned(_)
            | Update::SubagentState { .. }
            | Update::TaskSpawned(_)
            | Update::TaskProgress(_)
            | Update::TaskState { .. }
            | Update::Unreadable { .. }
            | Update::Notice(_)
            | Update::Ignored { .. } => None,
        }
    }

    /// Every captured `session_info_update` and `usage_update`, in every
    /// capture these tests read, keeps every key it sent: written back
    /// from what was decoded, it is the update as sent (`agents-session-info`
    /// decision 14). The captures hold each key of the design's inventory.
    #[test]
    fn every_captured_session_info_and_usage_update_keeps_every_key() {
        let mut keys = std::collections::BTreeSet::new();
        let mut read = 0;
        let logs = CAPTURES
            .iter()
            .chain(LIST_CAPTURES.iter())
            .chain(AUTH_CAPTURES.iter())
            .chain(ATTACH_CAPTURES.iter())
            .chain(INFO_CAPTURES.iter());
        for (name, log) in logs {
            for line in std::str::from_utf8(log).unwrap().lines() {
                let Some((dir, json)) = line.split_once('\t') else { continue };
                let Ok(value) = serde_json::from_str::<Value>(json) else {
                    continue;
                };
                let mut update = value["params"]["update"].clone();
                let kind = update["sessionUpdate"].as_str().unwrap_or_default().to_owned();
                if dir != "a>c" || !matches!(kind.as_str(), "session_info_update" | "usage_update") {
                    continue;
                }
                let decoded = session_update(value["params"].clone()).map(|u| u.update);
                let decoded = decoded.unwrap_or_else(|e| panic!("{name}: {e:?}: {json}"));
                update.as_object_mut().unwrap().remove("sessionUpdate");
                assert_eq!(said(&decoded).map(Value::Object), Some(update.clone()), "{name}: {json}");
                let flat = |prefix: &str, map: &Map<String, Value>| {
                    map.iter().map(|(key, _)| format!("{kind}:{prefix}{key}")).collect::<Vec<_>>()
                };
                keys.extend(flat("", update.as_object().unwrap()));
                if let Some(meta) = update["_meta"].as_object() {
                    keys.extend(flat("_meta.", meta));
                }
                read += 1;
            }
        }
        for key in [
            "session_info_update:title",
            "session_info_update:updatedAt",
            "session_info_update:_meta",
            "session_info_update:_meta.codex",
            "usage_update:used",
            "usage_update:size",
            "usage_update:cost",
            "usage_update:_meta",
            "usage_update:_meta._claude/model",
            "usage_update:_meta._claude/rateLimit",
            "usage_update:_meta._claude/origin",
        ] {
            assert!(keys.contains(key), "{key}: {keys:?}");
        }
        assert!(read >= 200, "{read}");
    }

    /// Every captured `usage_update` (OpenSpec change `agents-session-info`,
    /// decision 2) reads as the `used` and `size` it sent, and each agent's
    /// first in its reject capture exactly.
    #[test]
    fn every_captured_usage_update_reads_as_sent() {
        let mut firsts = Vec::new();
        let mut read = 0;
        for (name, log) in CAPTURES.iter().chain(LIST_CAPTURES.iter()) {
            let text = std::str::from_utf8(log).unwrap();
            let mut first = None;
            for line in text.lines() {
                let (dir, json) = line.split_once('\t').unwrap();
                // Gemini's login prompt on stdout isn't JSON.
                let Ok(value) = serde_json::from_str::<Value>(json) else {
                    continue;
                };
                let update = &value["params"]["update"];
                if dir != "a>c" || update["sessionUpdate"] != "usage_update" {
                    continue;
                }
                let sent = ContextUsage {
                    used: update["used"].as_u64().unwrap(),
                    size: update["size"].as_u64().unwrap(),
                };
                let decoded = session_update(value["params"].clone()).map(|u| u.update);
                let Ok(Update::Usage(decoded)) = decoded else {
                    panic!("{name}: {decoded:?}");
                };
                assert_eq!(decoded.usage, sent, "{name}: {json}");
                first.get_or_insert(sent);
                read += 1;
            }
            if let Some(first) = first {
                firsts.push((*name, first));
            }
        }
        let first = |name: &str| firsts.iter().find(|(n, _)| *n == name).map(|(_, u)| *u);
        let usage = |used, size| Some(ContextUsage { used, size });
        assert_eq!(first("claude-agent-acp-0.112.0-reject"), usage(24839, 400000));
        assert_eq!(first("codex-acp-2.12.0-reject"), usage(14201, 258400));
        assert_eq!(first("copilot-1.0.115-reject"), usage(17298, 922000));
        assert_eq!(first("antigravity-1.5.16-reject"), usage(0, 1048576));
        assert_eq!(first("claude-code-acp-0.16.2-reject"), None);
        assert!(read >= 60, "{read}");
    }

    /// Claude 0.112 and Codex 2.12 advertise `sessionCapabilities.title`;
    /// Copilot, Antigravity, claude-code-acp 0.16 and Gemini don't
    /// (`agents-session-info`, decision 8).
    #[test]
    fn the_captured_initialize_answers_say_which_agents_take_a_title() {
        for (name, log) in CAPTURES.iter().chain(LIST_CAPTURES.iter()) {
            let text = std::str::from_utf8(log).unwrap();
            let answer = text.lines().find_map(|line| {
                let (dir, json) = line.split_once('\t').unwrap();
                let value: Value = serde_json::from_str(json).ok()?;
                (dir == "a>c" && value["id"] == json!(1) && value.get("result").is_some())
                    .then(|| value["result"].clone())
            });
            let Some(answer) = answer else { continue };
            let Ok(initialized) = initialize_result(answer) else {
                continue;
            };
            let offered = name.starts_with("claude-agent-acp-0.112.0") || name.starts_with("codex-acp-2.12.0");
            assert_eq!(initialized.retitle, offered, "{name}");
        }
        let retitle = |caps: Value| {
            initialize_result(json!({"protocolVersion": 1, "agentCapabilities": {"sessionCapabilities": caps}}))
                .unwrap()
                .retitle
        };
        assert!(retitle(json!({"title": {}})));
        assert!(retitle(json!({"title": {"_meta": {}}})));
        for caps in [json!({}), json!({"title": null}), json!({"title": true}), json!({"title": []})] {
            assert!(!retitle(caps.clone()), "{caps}");
        }
    }

    /// OpenSpec change `agents-clear-rename`, task 2.1: every captured
    /// `initialize` answer reads `sessionCapabilities.close` as it is sent,
    /// and the current agents (Claude, Codex, Copilot, Antigravity) all
    /// advertise it.
    #[test]
    fn the_captured_initialize_answers_say_which_agents_close_a_conversation() {
        // Task 1.3's captures of a second conversation and its close.
        const CLEAR_CAPTURES: [(&str, &[u8]); 5] = [
            ("claude-agent-acp-0.117.0", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.0-two-sessions.log")),
            ("codex-acp-2.13.0", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-two-sessions.log")),
            ("copilot-1.0.123", include_bytes!("../../../tests/fixtures/acp/copilot-1.0.123-two-sessions.log")),
            ("copilot-1.0.124", include_bytes!("../../../tests/fixtures/acp/copilot-1.0.124-rename-command.log")),
            ("antigravity-1.5.27", include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.27-two-sessions.log")),
        ];
        let mut closing = Vec::new();
        for (name, log) in CAPTURES.iter().chain(LIST_CAPTURES.iter()).chain(CLEAR_CAPTURES.iter()) {
            let text = std::str::from_utf8(log).unwrap();
            let answer = text.lines().find_map(|line| {
                let (dir, json) = line.split_once('\t').unwrap();
                let value: Value = serde_json::from_str(json).ok()?;
                (dir == "a>c" && value["id"] == json!(1) && value.get("result").is_some())
                    .then(|| value["result"].clone())
            });
            let Some(answer) = answer else { continue };
            let sent = answer.pointer("/agentCapabilities/sessionCapabilities/close").is_some_and(Value::is_object);
            let Ok(initialized) = initialize_result(answer) else {
                continue;
            };
            assert_eq!(initialized.closes, sent, "{name}");
            if sent {
                closing.push(*name);
            }
        }
        for agent in [
            "claude-agent-acp-0.112.0",
            "codex-acp-2.12.0",
            "copilot-1.0.115",
            "antigravity-1.5.16",
            "claude-agent-acp-0.117.0",
            "codex-acp-2.13.0",
            "copilot-1.0.123",
            "copilot-1.0.124",
            "antigravity-1.5.27",
        ] {
            assert!(closing.iter().any(|name| name.starts_with(agent)), "{agent} advertises close: {closing:?}");
        }
        let closes = |caps: Value| {
            initialize_result(json!({"protocolVersion": 1, "agentCapabilities": {"sessionCapabilities": caps}}))
                .unwrap()
                .closes
        };
        assert!(closes(json!({"close": {}})));
        for caps in [json!({}), json!({"close": null}), json!({"close": true})] {
            assert!(!closes(caps.clone()), "{caps}");
        }
    }

    #[test]
    fn a_rename_answer_gives_the_stored_title_when_it_has_one() {
        assert_eq!(set_title_result(&json!({"title": "Stored"})), Ok(Some("Stored".into())));
        assert_eq!(set_title_result(&json!({})), Ok(None));
        assert_eq!(set_title_result(&json!({"title": 7})), Ok(None));
        assert_eq!(set_title_result(&json!({"title": null})), Ok(None));
        assert_eq!(set_title_result(&Value::Null), Ok(None));
        for bad in [json!("Stored"), json!([]), json!(1), json!(true)] {
            assert!(set_title_result(&bad).is_err(), "{bad}");
        }
    }

    /// `agents-billing-plan`, decision 11: the id beside a cost is read,
    /// bounded, and stays in the rest as sent; what isn't one is none, and
    /// the cost and the counts are read all the same.
    #[test]
    fn a_usage_update_names_the_model_that_ran() {
        let read = |meta: Value| {
            let update = json!({"sessionUpdate": "usage_update", "used": 1, "size": 2,
                "cost": {"amount": 0.25, "currency": "USD"}, "_meta": meta});
            match session_update(json!({"sessionId": "s", "update": update})).map(|read| read.update) {
                Ok(Update::Usage(update)) => {
                    assert!(matches!(update.cost, Patch::Set(_)), "{meta}");
                    assert_eq!((update.usage, update.rest.get("_meta")), (ContextUsage { used: 1, size: 2 }, Some(&meta)));
                    update.model
                }
                other => panic!("{meta} made the update malformed: {other:?}"),
            }
        };
        assert_eq!(read(json!({"_claude/model": "claude-opus-5-5"})).as_deref(), Some("claude-opus-5-5"));
        assert_eq!(read(json!({"_claude/model": " claude-opus-5-5 "})).as_deref(), Some("claude-opus-5-5"));
        let longest = "m".repeat(crate::usage::MAX_TEXT);
        assert_eq!(read(json!({"_claude/model": longest})), Some(longest));
        for odd in [
            json!({}),
            json!(null),
            json!("claude-opus-5-5"),
            json!([{"_claude/model": "claude-opus-5-5"}]),
            json!({"_claude/model": null}),
            json!({"_claude/model": ""}),
            json!({"_claude/model": " \t"}),
            json!({"_claude/model": 5}),
            json!({"_claude/model": ["claude-opus-5-5"]}),
            json!({"_claude/model": {"id": "claude-opus-5-5"}}),
            json!({"_claude/model": "claude\nopus"}),
            json!({"_claude/model": "m".repeat(crate::usage::MAX_TEXT + 1)}),
        ] {
            assert_eq!(read(odd.clone()), None, "{odd}");
        }
    }

    /// Every cost claude-agent-acp sent in a capture names its model, by an
    /// id the picker doesn't show.
    #[test]
    fn the_captured_costs_name_their_model() {
        const LOGS: [&str; 5] = [
            include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.112.0-list.log"),
            include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.113.0-usage-cost.log"),
            include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-plan.log"),
            include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-usage-cost.log"),
            include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-subagent-parallel.log"),
        ];
        let mut models: Vec<Vec<String>> = Vec::new();
        for log in LOGS {
            let sent = log.lines().filter_map(|line| line.strip_prefix("a>c\t"));
            let updates = sent.filter(|line| line.contains("usage_update")).filter_map(|line| match decode(line.as_bytes()) {
                Ok(Message::Notification { params, .. }) => session_update(params).ok().map(|read| read.update),
                _ => None,
            });
            let costs = updates.filter_map(|update| match update {
                Update::Usage(UsageUpdate { cost: Patch::Set(_), model, .. }) => Some(model.expect("a cost names its model")),
                _ => None,
            });
            models.push(costs.collect());
        }
        let each = |model: &str, count: usize| vec![model.to_owned(); count];
        assert_eq!(models, [
            each("claude-haiku-5-5", 2),
            each("claude-sonnet-5-5", 3),
            each("claude-sonnet-5-5", 2),
            each("claude-opus-5-5", 2),
            each("claude-opus-5-5", 5),
        ]);
    }

    #[test]
    fn a_usage_update_needs_whole_numbers_and_keeps_its_cost_and_every_other_key() {
        let read = |update: Value| {
            let mut update = update;
            update["sessionUpdate"] = json!("usage_update");
            session_update(json!({"sessionId": "s", "update": update})).map(|u| u.update)
        };
        let usage = |used, size, cost, rest| {
            Ok(Update::Usage(UsageUpdate {
                usage: ContextUsage { used, size },
                cost,
                model: None,
                rest: object(rest),
            }))
        };
        let usd = |amount: f64| {
            Patch::Set(CostForm {
                amount: serde_json::Number::from_f64(amount).unwrap(),
                currency: "USD".into(),
            })
        };
        assert_eq!(
            read(json!({"used": 53000, "size": 200000, "cost": {"amount": 0.0052, "currency": "USD"}})),
            usage(53000, 200000, usd(0.0052), json!({}))
        );
        assert_eq!(
            read(json!({"used": u64::MAX, "size": 0, "_meta": {"x": 1}})),
            usage(u64::MAX, 0, Patch::Keep, json!({"_meta": {"x": 1}}))
        );
        assert_eq!(read(json!({"used": 1, "size": 2, "cost": null})), usage(1, 2, Patch::Clear, json!({})));
        // A cost of another shape is kept as sent, and keeps the cost.
        for odd in [
            json!({"amount": "0.1", "currency": "USD"}),
            json!({"amount": 0.1}),
            json!({"amount": 0.1, "currency": "USD", "scope": "turn"}),
            json!(0.1),
        ] {
            assert_eq!(
                read(json!({"used": 1, "size": 2, "cost": odd})),
                usage(1, 2, Patch::Keep, json!({"cost": odd})),
                "{odd}"
            );
        }
        for bad in [
            json!({"size": 200000}),
            json!({"used": 1}),
            json!({"used": -1, "size": 200000}),
            json!({"used": 1.5, "size": 200000}),
            json!({"used": 1, "size": 2.0}),
            json!({"used": "1", "size": 200000}),
            json!({"used": 1, "size": null}),
            json!({"used": 1, "size": -200000}),
        ] {
            assert!(read(bad.clone()).is_err(), "{bad}");
        }
    }

    /// Claude, Antigravity and Copilot name the conversation; Codex sends
    /// `_meta` alone, which keeps the title.
    #[test]
    fn the_captured_session_info_updates_set_a_title_but_codexs_keep_it() {
        let titles = |name: &str| -> Vec<Patch<String>> {
            let (_, bytes) = CAPTURES
                .iter()
                .find(|(capture, _)| *capture == name)
                .unwrap_or_else(|| panic!("no capture {name}"));
            decode_capture(bytes)
                .1
                .into_iter()
                .flatten()
                .filter_map(|line| match line {
                    Decoded::Update(Update::SessionInfo(InfoUpdate { title, .. })) => Some(title),
                    Decoded::Update(_)
                    | Decoded::Permission(_)
                    | Decoded::Initialized(_)
                    | Decoded::NewSession
                    | Decoded::Stopped(_)
                    | Decoded::NotBrindles
                    | Decoded::Ignored
                    | Decoded::Elicitation(_)
                    | Decoded::Bad(_) => None,
                })
                .collect()
        };
        let set = |title: &str| Patch::Set(title.to_owned());
        assert_eq!(
            titles("claude-agent-acp-0.112.0-auto"),
            [set("Hello.txt file creation")]
        );
        assert_eq!(
            titles("antigravity-1.5.16-reject"),
            [set("Create Hello.txt File")]
        );
        let copilot = titles("copilot-1.0.115-reject");
        assert!(
            matches!(&copilot[..], [Patch::Set(title)] if title.starts_with("Please create a file named hello.txt")),
            "{copilot:?}"
        );
        assert_eq!(titles("codex-acp-2.12.0-reject"), vec![Patch::Keep; 4]);
    }

    #[test]
    fn antigravitys_string_permission_id_is_kept_verbatim() {
        let lines = capture_lines(CAPTURES[0].1);
        let ids: Vec<String> = lines
            .iter()
            .filter(|(d, _)| *d == "a>c")
            .filter_map(|(_, line)| match decode(line) {
                Ok(Message::Request { id, .. }) => Some(id.encode()),
                _ => None,
            })
            .collect();
        assert_eq!(ids, [r#""1""#]);
    }

    #[test]
    fn geminis_login_prompt_on_stdout_is_never_a_message() {
        let (count, decoded) = decode_capture(CAPTURES[8].1);
        assert_eq!(count, 11);
        assert_eq!(decoded.len(), 10);
        let blank = decoded
            .iter()
            .filter(|d| **d == Err(Malformed::Blank))
            .count();
        let text = decoded
            .iter()
            .filter(|d| **d == Err(Malformed::NotJson))
            .count();
        assert_eq!((blank, text), (4, 6));
    }

    #[test]
    fn the_handwritten_unknown_values_are_each_confined_to_their_message() {
        let (count, decoded) = decode_capture(CAPTURES[9].1);
        assert_eq!(count, 11);
        let decoded: Vec<Decoded> = decoded
            .into_iter()
            .map(|d| d.unwrap_or_else(|e| panic!("{e:?}")))
            .map(|d| match d {
                Decoded::Bad(_) => Decoded::Bad(String::new()),
                other => other,
            })
            .collect();
        let teleport = |status| ToolChange {
            call: "call-1".into(),
            title: Patch::Set("Teleport a file".into()),
            kind: Patch::Set(ToolKind::Other),
            status,
            // Its kind isn't one that anybody knows.
            detail: ToolDetail { odd: true, ..ToolDetail::default() },
        };
        let option = |id: &str, name: &str, kind| RequestedOption {
            id: id.into(),
            name: name.into(),
            kind,
        };
        assert_eq!(
            decoded,
            [
                Decoded::Update(Update::Ignored {
                    kind: "brand_new_kind".into()
                }),
                // An unknown content block and a tool call without a title
                // each lose only their own update.
                Decoded::Bad(String::new()),
                Decoded::Update(Update::ToolCall(ToolCall {
                    call: "call-1".into(),
                    title: "Teleport a file".into(),
                    kind: ToolKind::Other,
                    status: ToolStatus::Pending,
                    detail: ToolDetail {
                        odd: true,
                        content: Patch::Set(Vec::new()),
                        ..ToolDetail::default()
                    },
                })),
                Decoded::Update(Update::ToolChanged(ToolChange {
                    title: Patch::Keep,
                    ..teleport(Patch::Keep)
                })),
                Decoded::Bad(String::new()),
                Decoded::Permission(PermissionRequest {
                    session_id: "sess-1".into(),
                    call: RequestedCall::Read(Box::new(teleport(Patch::Keep))),
                    options: vec![
                        option(
                            "allow",
                            "Allow",
                            OptionKind::Known(PermissionKind::AllowOnce)
                        ),
                        option(
                            "session",
                            "Allow for this session",
                            OptionKind::Unknown {
                                name: "allow_for_session".into()
                            }
                        ),
                        option(
                            "reject",
                            "Reject",
                            OptionKind::Known(PermissionKind::RejectOnce)
                        ),
                    ],
                    presentation: AirRecord::Absent,
                    bare: true,
                    raw_input: None,
                    // Its kind is none that is known.
                    whole: false,
                }),
                Decoded::Permission(PermissionRequest {
                    session_id: "sess-1".into(),
                    call: RequestedCall::Read(Box::new(teleport(Patch::Keep))),
                    options: vec![
                        option(
                            "allow",
                            "Allow",
                            OptionKind::Known(PermissionKind::AllowOnce)
                        ),
                        option(
                            "reject",
                            "Reject",
                            OptionKind::Known(PermissionKind::RejectOnce)
                        ),
                    ],
                    presentation: AirRecord::Absent,
                    bare: true,
                    raw_input: None,
                    // Its kind is none that is known.
                    whole: false,
                }),
                Decoded::Stopped(StopReason::Other {
                    name: "paused_for_review".into()
                }),
                Decoded::Stopped(StopReason::EndTurn),
            ]
        );
    }

    /// Hand-written answers no captured agent gave, one JSON-RPC line each.
    fn jsonl(bytes: &[u8]) -> Vec<Message> {
        bytes
            .split(|b| *b == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| decode(line).unwrap_or_else(|e| panic!("{e:?}")))
            .collect()
    }

    #[test]
    fn an_initialize_32022_names_the_versions_or_none_without_data() {
        let messages = jsonl(include_bytes!(
            "../../../tests/fixtures/acp/initialize-32022.jsonl"
        ));
        let failures: Vec<Failure> = messages
            .iter()
            .map(|message| match message {
                Message::Error { id, error } => {
                    assert_eq!(id, &Some(Id::number(1)));
                    failure(error)
                }
                other => panic!("not an error: {other:?}"),
            })
            .collect();
        let refused = |supported| Failure::VersionRefused { supported };
        assert_eq!(failures, [refused(Some(vec![2])), refused(None)]);
    }

    #[test]
    fn an_initialize_success_with_version_2_decodes_with_its_version() {
        let messages = jsonl(include_bytes!(
            "../../../tests/fixtures/acp/initialize-v2-reply.jsonl"
        ));
        let [Message::Response { id, result }] = messages.as_slice() else {
            panic!("{messages:?}");
        };
        assert_eq!(id, &Id::number(1));
        assert_eq!(
            initialize_result(result.clone()).map(|init| init.protocol_version),
            Ok(2)
        );
    }

    #[test]
    fn a_prompt_answered_32000_is_an_auth_required_error() {
        let messages = jsonl(include_bytes!(
            "../../../tests/fixtures/acp/prompt-auth-required.jsonl"
        ));
        let [Message::Error { id, error }] = messages.as_slice() else {
            panic!("{messages:?}");
        };
        assert_eq!((id, error.code), (&Some(Id::number(3)), AUTH_REQUIRED));
        assert!(!error.message.is_empty());
    }

    /// A fixed-seed xorshift, so the fuzz run is the same every time.
    struct XorShift(u64);

    impl XorShift {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n.max(1) as u64) as usize
        }
    }

    #[test]
    fn mutated_lines_never_panic_the_decoders() {
        let mut rng = XorShift(0x9e37_79b9_7f4a_7c15);
        let mut seeds: Vec<&[u8]> = CAPTURES
            .iter()
            .flat_map(|(_, bytes)| capture_lines(bytes))
            .map(|(_, line)| line)
            .collect();
        // The quota fixtures, a few times each so the mutations reach them
        // among the captures' many lines (`agents-quota-status`, review M3).
        for _ in 0..64 {
            seeds.extend(QUOTA_FIXTURES.iter().map(|fixture| fixture.trim_end().as_bytes()));
        }
        let alphabet = b"{}[]\":,0123456789-.eE \\ntrufalsjoic\xff\xc3";
        for _ in 0..20_000 {
            let mut line = seeds[rng.below(seeds.len())].to_vec();
            for _ in 0..=rng.below(4) {
                let at = rng.below(line.len() + 1);
                match rng.below(3) {
                    0 if at < line.len() => {
                        line.remove(at);
                    }
                    1 => line.insert(at, alphabet[rng.below(alphabet.len())]),
                    _ => line.truncate(at),
                }
            }
            if let Ok(message) = decode(&line) {
                let value = match message {
                    Message::Request { params, .. } | Message::Notification { params, .. } => {
                        params
                    }
                    Message::Response { result, .. } => result,
                    Message::Error { error, .. } => error.data.unwrap_or(Value::Null),
                };
                let _ = session_update(value.clone());
                let _ = permission_request(value.clone());
                let _ = initialize_result(value.clone());
                let _ = new_session_result(value.clone());
                let _ = resume_result(value.clone());
                let _ = load_result(value.clone());
                let _ = prompt_result(&value);
                let _ = cancel_request(&value);
                let _ = quota_snapshot(&value, 0);
                let _ = quota_snapshot(&value, u64::MAX);
                let _ = offers_quota(&value);
                let _ = failure(&RpcError {
                    code: QUOTA_EXCEEDED,
                    message: String::new(),
                    data: Some(value.clone()),
                });
            }
        }
    }

    // --- tool content (`agents-tool-content` task 3.4) -------------------

    /// Every tool call, update and permission request's detail in a capture.
    fn details(bytes: &[u8]) -> Vec<ToolDetail> {
        decode_capture(bytes)
            .1
            .into_iter()
            .flatten()
            .filter_map(|line| match line {
                Decoded::Update(Update::ToolCall(call)) => Some(call.detail),
                Decoded::Update(Update::ToolChanged(change)) => Some(change.detail),
                Decoded::Permission(request) => request.call.read().map(|call| call.detail),
                Decoded::Update(_)
                | Decoded::Initialized(_)
                | Decoded::NewSession
                | Decoded::Stopped(_)
                | Decoded::NotBrindles
                | Decoded::Ignored
                | Decoded::Elicitation(_)
                | Decoded::Bad(_) => None,
            })
            .collect()
    }

    fn capture(name: &str) -> &'static [u8] {
        CAPTURES
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, bytes)| *bytes)
            .unwrap_or_else(|| panic!("no capture {name}"))
    }

    #[test]
    fn every_captured_tool_calls_content_reads_whole() {
        let mut items = 0;
        for (name, bytes) in CAPTURES {
            for detail in details(bytes) {
                assert_eq!(detail.unreadable, 0, "{name}: {detail:?}");
                if let Patch::Set(content) = &detail.content {
                    items += content.len();
                    for item in content {
                        assert!(
                            !matches!(item, ToolItemForm::Unknown { .. }),
                            "{name}: {item:?}"
                        );
                    }
                }
            }
        }
        assert!(items > 20, "{items}");
        // The edits: Claude's fragment and Antigravity's request and
        // whole file, each a diff with its old text.
        for name in [
            "claude-agent-acp-0.112.0-edit-run",
            "antigravity-1.5.16-edit-run",
        ] {
            let diffs: Vec<(String, Option<String>, String)> = details(capture(name))
                .into_iter()
                .filter_map(|detail| match detail.content {
                    Patch::Set(items) => Some(items),
                    Patch::Keep | Patch::Clear => None,
                })
                .flatten()
                .filter_map(|item| match item {
                    ToolItemForm::RawDiff { path, old, new } => Some((path, old, new)),
                    ToolItemForm::Content(_)
                    | ToolItemForm::Terminal { .. }
                    | ToolItemForm::Patched { .. }
                    | ToolItemForm::Unavailable { .. }
                    | ToolItemForm::Unknown { .. } => None,
                })
                .collect();
            assert!(!diffs.is_empty(), "{name}");
            for (path, old, new) in diffs {
                assert!(path.ends_with("notes.txt"), "{name}: {path}");
                assert!(old.is_some_and(|old| old.contains("apple")), "{name}");
                assert!(new.contains("banana"), "{name}");
            }
        }
    }

    #[test]
    fn codexs_meta_updates_read_as_output_forms() {
        let outputs: Vec<OutputForm> = details(capture("codex-acp-2.12.0-edit-run"))
            .into_iter()
            .flat_map(|detail| detail.outputs)
            .collect();
        assert!(outputs.iter().any(|form| matches!(form,
            OutputForm::Opened { cwd: Some(cwd), command: None, .. } if cwd == "/home/user/scratch")));
        assert!(outputs.iter().any(|form| matches!(form,
            OutputForm::Appended { bytes, .. } if bytes == b"1\n2\n3\n4\n")));
        assert!(outputs.iter().any(|form| matches!(
            form,
            OutputForm::Exited {
                exit: Some(Exit::Code { code: 0 }),
                ..
            }
        )));
        // The rejected command's exit has neither a code nor a signal.
        let rejected: Vec<OutputForm> = details(capture("codex-acp-2.12.0-reject"))
            .into_iter()
            .flat_map(|detail| detail.outputs)
            .collect();
        assert!(
            rejected
                .iter()
                .any(|form| matches!(form, OutputForm::Exited { exit: None, .. })),
            "{rejected:?}"
        );
    }

    fn changed(update: Value) -> ToolChange {
        let mut params =
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed"});
        if let (Some(params), Some(update)) = (params.as_object_mut(), update.as_object()) {
            params.extend(update.clone());
        }
        match session_update(json!({"sessionId": "s", "update": params})) {
            Ok(SessionUpdate {
                update: Update::ToolChanged(change),
                ..
            }) => change,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_bad_item_is_left_out_and_counted_keeping_the_update() {
        let change = changed(json!({"content": [
            {"type": "content", "content": {"type": "text", "text": "ok"}},
            {"type": "diff", "path": "/a", "oldText": "x"},
            {"type": "content"},
            {"no": "type"},
            {"type": "hologram", "id": 1},
            {"type": "content", "content": {"type": "image", "data": "", "mimeType": "image/png"}},
            {"type": "diff", "path": "/b", "newText": "new"},
            {"type": "terminal", "terminalId": "t1"},
        ]}));
        assert_eq!(change.status, Patch::Set(ToolStatus::Completed));
        assert_eq!(change.detail.unreadable, 3);
        assert_eq!(
            change.detail.content,
            Patch::Set(vec![
                ToolItemForm::Content(Content::Text("ok".into())),
                ToolItemForm::Unknown {
                    kind: "hologram".into()
                },
                ToolItemForm::Content(Content::Other(ContentKind::Image)),
                ToolItemForm::RawDiff {
                    path: "/b".into(),
                    old: None,
                    new: "new".into()
                },
                ToolItemForm::Terminal {
                    terminal: "t1".into()
                },
            ])
        );
        // Content that isn't a list is one unreadable item.
        let change = changed(json!({"content": {"type": "terminal"}}));
        assert_eq!(
            (change.detail.unreadable, change.detail.content),
            (1, Patch::Keep)
        );
        // No content, or null, keeps the call's.
        assert_eq!(changed(json!({})).detail.content, Patch::Keep);
        assert_eq!(
            changed(json!({"content": null})).detail.content,
            Patch::Keep
        );
    }

    #[test]
    fn raw_values_read_as_text_and_locations_by_their_path() {
        let change = changed(json!({
            "rawInput": "ls -la",
            "rawOutput": {"output": "a\n", "exit_code": 0},
            "locations": [{"path": "/w/a.rs", "line": 3}, {"path": "/w/b.rs"}, {"line": 4}],
        }));
        assert_eq!(change.detail.input, Patch::Set("ls -la".into()));
        assert_eq!(
            change.detail.result,
            // Indented, in the order sent.
            Patch::Set("{\n  \"output\": \"a\\n\",\n  \"exit_code\": 0\n}".into())
        );
        assert_eq!(
            change.detail.locations,
            Patch::Set(vec![
                Location {
                    path: "/w/a.rs".into(),
                    line: Some(3)
                },
                Location {
                    path: "/w/b.rs".into(),
                    line: None
                },
            ])
        );
        assert_eq!(changed(json!({"rawInput": null})).detail.input, Patch::Keep);
    }

    /// The raw input a change decodes to, as text.
    fn raw_input(value: Value) -> String {
        match changed(json!({ "rawInput": value })).detail.input {
            Patch::Set(text) => text,
            other => panic!("{other:?}"),
        }
    }

    /// A `rawInput` of 120 nested arrays around 200,000 zeros, whose
    /// indented form is about 50 MB, decodes to at most `RAW_LIMIT + 4`
    /// bytes (`agents-event-bounds` B-2, task 4.6).
    #[test]
    fn a_deep_raw_value_decodes_to_at_most_its_bound() {
        let mut value = Value::Array(vec![json!(0); 200_000]);
        for _ in 0..120 {
            value = Value::Array(vec![value]);
        }
        // The capped writer is offered at most its limit plus one write.
        let capped = pretty_capped(&value, RAW_CAP);
        assert!(capped.offered <= RAW_CAP + capped.largest, "{} offered", capped.offered);
        let text = raw_input(value);
        assert!(text.len() <= RAW_LIMIT + 4, "{}", text.len());
        assert!(text.starts_with("[\n  [\n"), "{}", &text[..16]);
    }

    /// The capped writer keeps whole characters: a cut inside one drops
    /// it.
    #[test]
    fn a_capped_value_keeps_whole_characters() {
        let value = json!(["é".repeat(100)]);
        // `[\n  "` is 5 bytes, so 10 bytes end inside the third `é`.
        let capped = pretty_capped(&value, 10);
        assert_eq!(capped.text(), "[\n  \"éé");
        let whole = pretty_capped(&value, RAW_CAP).text();
        assert_eq!(whole, serde_json::to_string_pretty(&value).unwrap());
    }

    /// A 1 MiB raw string is cut at `RAW_LIMIT + 4`, at a character
    /// boundary.
    #[test]
    fn a_long_raw_string_is_cut_at_its_bound_at_a_character_boundary() {
        let long = format!("a{}", "é".repeat(512 * 1024));
        let text = raw_input(json!(long));
        assert_eq!(text, format!("a{}", "é".repeat((RAW_LIMIT + 4 - 1) / 2)));
    }

    #[test]
    fn a_new_call_without_content_has_none() {
        let Ok(SessionUpdate {
            update: Update::ToolCall(call),
            ..
        }) = session_update(json!({"sessionId": "s", "update":
            {"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "Run"}}))
        else {
            panic!("didn't decode");
        };
        assert_eq!(call.detail.content, Patch::Set(Vec::new()));
        // A permission request's toolCall reads the same way.
        let Ok(request) = permission_request(json!({"sessionId": "s", "options": [],
            "toolCall": {"toolCallId": "c1", "rawInput": {"command": "rm"},
                "content": [{"type": "diff", "path": "/a", "oldText": "1", "newText": "2"}]}}))
        else {
            panic!("didn't decode");
        };
        let detail = request.call.read().map(|call| call.detail).unwrap_or_default();
        assert_eq!(
            detail.input,
            Patch::Set("{\n  \"command\": \"rm\"\n}".into())
        );
        assert!(matches!(&detail.content, Patch::Set(items) if items.len() == 1));
    }

    /// A tool call update with every field the decoder reads, by hand or
    /// through the crate.
    fn every_field_update() -> Value {
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "title": "Edit a.txt",
            "kind": "edit", "status": "in_progress",
            "content": [
                {"type": "content", "content": {"type": "text", "text": "plan"}},
                {"type": "diff", "path": "/w/a.txt", "oldText": "1\n", "newText": "2\n"},
                {"type": "diff", "path": "/w/b.txt", "newText": "new\n"},
                {"type": "terminal", "terminalId": "t1"},
                {"type": "hologram"},
                {"type": "diff"}
            ],
            "locations": [{"path": "/w/a.txt", "line": 3}, {"path": "/w/b.txt"}, {"line": 1}],
            "rawInput": {"path": "a.txt"}, "rawOutput": "done",
            "_meta": {"terminal_output_delta": {"terminal_id": "t1", "data": "ok\n"}}})
    }

    fn every_field_change() -> ToolChange {
        ToolChange {
            call: "c1".into(),
            title: Patch::Set("Edit a.txt".into()),
            kind: Patch::Set(ToolKind::Edit),
            status: Patch::Set(ToolStatus::InProgress),
            detail: ToolDetail {
                // Its hologram.
                odd: true,
                tool: None,
                command: InputCommand::Absent,
                directory: Patch::Keep,
                content: Patch::Set(vec![
                    ToolItemForm::Content(Content::Text("plan".into())),
                    ToolItemForm::RawDiff {
                        path: "/w/a.txt".into(),
                        old: Some("1\n".into()),
                        new: "2\n".into(),
                    },
                    ToolItemForm::RawDiff {
                        path: "/w/b.txt".into(),
                        old: None,
                        new: "new\n".into(),
                    },
                    ToolItemForm::Terminal {
                        terminal: "t1".into(),
                    },
                    ToolItemForm::Unknown {
                        kind: "hologram".into(),
                    },
                ]),
                // One content item and one location.
                unreadable: 2,
                locations: Patch::Set(vec![
                    Location {
                        path: "/w/a.txt".into(),
                        line: Some(3),
                    },
                    Location {
                        path: "/w/b.txt".into(),
                        line: None,
                    },
                ]),
                input: Patch::Set("{\n  \"path\": \"a.txt\"\n}".into()),
                result: Patch::Set("done".into()),
                outputs: vec![OutputForm::Appended {
                    terminal: "t1".into(),
                    bytes: b"ok\n".to_vec(),
                }],
                hint: None,
                backgrounded: false,
                parent: None,
                sends_message: false,
                message: Said::Unreadable,
                plan_file: None,
                steps: None,
                // Its raw input is no send of Brindle's tool in any
                // agent's way (`acp/v1/mcp.rs`).
                mcp: mcp::ways(&json!({"rawInput": {"path": "a.txt"}})),
            },
        }
    }

    /// `agents-checkpoint-deltas` decision 12: an update moved into the
    /// decoder, its fields taken out of it, reads as it did borrowed.
    #[test]
    fn a_tool_update_moved_into_the_decoder_keeps_every_field() {
        let decoded = session_update(json!({"sessionId": "s", "update": every_field_update()}));
        assert_eq!(
            decoded,
            Ok(SessionUpdate {
                session_id: "s".into(),
                update: Update::ToolChanged(every_field_change()),
            })
        );
        let mut call = every_field_update();
        call["sessionUpdate"] = json!("tool_call");
        let Ok(SessionUpdate {
            update: Update::ToolCall(call),
            ..
        }) = session_update(json!({"sessionId": "s", "update": call}))
        else {
            panic!("didn't decode");
        };
        let change = every_field_change();
        assert_eq!(
            (call.call, call.title, call.kind, call.status, call.detail),
            (
                change.call,
                "Edit a.txt".into(),
                ToolKind::Edit,
                ToolStatus::InProgress,
                change.detail
            )
        );
    }

    #[test]
    fn a_permission_request_moved_into_the_decoder_keeps_its_call_and_options() {
        let request = permission_request(json!({"sessionId": "s",
            "options": [
                {"optionId": "a", "name": "Allow", "kind": "allow_once"},
                {"optionId": "r", "name": "Reject", "kind": "reject_always"}
            ],
            "toolCall": every_field_update()}));
        assert_eq!(
            request,
            Ok(PermissionRequest {
                session_id: "s".into(),
                call: RequestedCall::Read(Box::new(every_field_change())),
                options: vec![
                    RequestedOption {
                        id: "a".into(),
                        name: "Allow".into(),
                        kind: OptionKind::Known(PermissionKind::AllowOnce),
                    },
                    RequestedOption {
                        id: "r".into(),
                        name: "Reject".into(),
                        kind: OptionKind::Known(PermissionKind::RejectAlways),
                    },
                ],
                presentation: AirRecord::Absent,
                bare: false,
                raw_input: Some(json!({"path": "a.txt"})),
                // Its hologram.
                whole: false,
            })
        );
    }

    /// OpenSpec change `agents-permission-row-order`, decision 3: a
    /// `toolCall` that doesn't read is kept as it was sent, not dropped;
    /// one that is absent isn't one that doesn't read.
    #[test]
    fn a_tool_call_that_doesnt_read_is_kept_as_sent() {
        let call = |call: Value| permission_request(json!({"sessionId": "s", "options": [], "toolCall": call})).map(|request| request.call);
        for sent in [json!({"rawInput": {"command": "rm -rf x"}}), json!({"toolCallId": 7, "title": "T"}), json!("rm -rf x"), json!([1])] {
            let Ok(RequestedCall::Unread(kept)) = call(sent.clone()) else { panic!("{sent}") };
            assert_eq!(serde_json::from_str::<Value>(&kept).ok(), Some(sent));
        }
        assert_eq!(call(Value::Null), Ok(RequestedCall::Absent));
        let huge = call(json!({"rawInput": "x".repeat(3 * RAW_LIMIT)}));
        assert!(matches!(huge, Ok(RequestedCall::Unread(kept)) if kept.len() > RAW_LIMIT && kept.len() <= RAW_CAP));
    }

    /// Locations that can't be read are counted with the content items that
    /// can't, so a request with only those doesn't look as if it had none.
    #[test]
    fn what_a_tool_call_holds_that_cant_be_read_is_counted() {
        let detail = |fields: Value| {
            let mut update = json!({"toolCallId": "c1"});
            update.as_object_mut().expect("an object").extend(fields.as_object().cloned().unwrap_or_default());
            tool_change(update).map(|change| (change.detail.unreadable, change.detail.locations))
        };
        let kept = |path: &str| Patch::Set(vec![Location { path: path.into(), line: None }]);
        assert_eq!(detail(json!({"content": "a", "locations": [{"path": "/a"}]})), Ok((1, kept("/a"))));
        assert_eq!(detail(json!({"content": [7], "locations": [{"line": 1}, {"path": "/a"}]})), Ok((2, kept("/a"))));
        assert_eq!(detail(json!({"locations": "/a"})), Ok((1, Patch::Keep)));
        assert_eq!(detail(json!({"locations": null, "content": null})), Ok((0, Patch::Keep)));
    }

    // --- a request's command (`agents-permission-command`) ---------------

    /// Each agent's captured requests: a command's is read from the field
    /// that agent names it in, whatever its title, and an edit's, a read's
    /// and a plan's have none.
    #[test]
    fn each_agents_captured_requests_name_their_command() {
        let asked = |bytes: &[u8]| -> Vec<(String, InputCommand)> {
            decode_capture(bytes)
                .1
                .into_iter()
                .filter_map(|decoded| match decoded {
                    Ok(Decoded::Permission(request)) => request.call.read(),
                    Ok(_) | Err(_) => None,
                })
                .map(|call| (call.title.value().cloned().unwrap_or_default(), call.detail.command))
                .collect()
        };
        // Codex wraps the command in its shell, and names the directory.
        let codex = asked(include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-goal-codex.log"));
        assert_eq!(codex.len(), 4);
        for (title, command) in &codex {
            let InputCommand::Read(command) = command else { panic!("{title}: {command:?}") };
            assert!(command.text.starts_with("\"C:\\\\Program Files\\\\PowerShell\\\\7\\\\pwsh.exe\" -Command '"), "{command:?}");
            assert!(command.cwd.as_deref().is_some_and(|cwd| cwd.starts_with("C:\\Users\\")), "{command:?}");
        }
        // The others' title is the command.
        for (bytes, count) in [
            (&include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.119.2-steering.log")[..], 1),
            (include_bytes!("../../../tests/fixtures/acp/copilot-1.0.127-shared-cwd.log"), 1),
            (include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.27-shared-cwd.log"), 2),
        ] {
            let requests = asked(bytes);
            assert_eq!(requests.len(), count);
            for (title, command) in requests {
                assert_eq!(command, InputCommand::Read(CommandForm { text: title, cwd: None }));
            }
        }
        // An edit, a read outside the workspace, and plans.
        for bytes in [
            &include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-shared-permission.log")[..],
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.13.0-air-plan-stream.log"),
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-plan.log"),
            include_bytes!("../../../tests/fixtures/acp/copilot-1.0.117-attach-link-at-home.log"),
            include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.16-reject.log"),
        ] {
            let requests = asked(bytes);
            assert!(!requests.is_empty());
            for (title, command) in requests {
                assert_eq!(command, InputCommand::Absent, "{title}");
            }
        }
    }

    /// A raw input's command is one string field of a name agents use; one
    /// that is there in any other form is unread, never joined or guessed;
    /// and a raw input kept as text reads as it did.
    #[test]
    fn a_command_is_a_string_field_of_the_raw_input() {
        for unnamed in [json!("rm -rf /"), json!(["ls"])] {
            assert_eq!(command(&unnamed), InputCommand::Unnamed, "{unnamed}");
        }
        for unread in [
            json!({"command": ["bash", "-lc", "ls"]}),
            json!({"command": "  "}),
            json!({"command": 7}),
            json!({"cmd": "ls"}),
            json!({"shell_command": "ls"}),
            json!({"argv": ["ls"]}),
            json!({"commands": ["ls", "rm"]}),
            json!({"command": "ls", "CommandLine": "rm"}),
            json!({"command": "ls", "Command": "rm"}),
        ] {
            assert_eq!(command(&unread), InputCommand::Unread, "{unread}");
        }
        for absent in [json!(null), json!({}), json!({"file_path": "/w/a"}), json!({"timeout": 5})] {
            assert_eq!(command(&absent), InputCommand::Absent, "{absent}");
        }
        let whole = json!({"command": "ls", "cwd": "/w"});
        let form = CommandForm { text: "ls".into(), cwd: Some("/w".into()) };
        assert_eq!(command(&whole), InputCommand::Read(form.clone()));
        assert_eq!(command_in(&pretty_capped(&whole, RAW_CAP).text()), InputCommand::Read(form.clone()));
        assert_eq!(command_in("{\n  \"command\": \"ls…"), InputCommand::Unnamed, "one that was cut");
        assert_eq!(command(&json!({"command": "ls", "cwd": 1})), InputCommand::Read(CommandForm { cwd: None, ..form.clone() }));
        // Copilot's list of the programs beside the command.
        assert_eq!(
            command(&json!({"command": "ls", "commands": ["ls"]})),
            InputCommand::Read(CommandForm { cwd: None, ..form })
        );
    }

    // --- AIR (`agents-air-extensions` tasks 3.2, 3.3 and 3.8) ------------

    /// The AIR captures of task 1.1, both declarations.
    const AIR_CAPTURE_NAMES: [&str; 14] = [
        "bash", "compact", "edit-write", "mcp-skill", "options", "plan", "suggestion",
        "old-bash", "old-compact", "old-edit-write", "old-mcp-skill", "old-options", "old-plan", "old-suggestion",
    ];

    fn air_capture(name: &str) -> &'static [u8] {
        match name {
            "bash" => include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-bash.log"),
            "compact" => include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-compact.log"),
            "edit-write" => include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-edit-write.log"),
            "mcp-skill" => include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-mcp-skill.log"),
            "options" => include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-options.log"),
            "plan" => include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-plan.log"),
            "suggestion" => include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-suggestion.log"),
            "old-bash" => include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-old-bash.log"),
            "old-compact" => include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-old-compact.log"),
            "old-edit-write" => {
                include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-old-edit-write.log")
            }
            "old-mcp-skill" => include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-old-mcp-skill.log"),
            "old-options" => include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-old-options.log"),
            "old-plan" => include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-old-plan.log"),
            "old-suggestion" => {
                include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-old-suggestion.log")
            }
            other => panic!("no capture {other}"),
        }
    }

    #[test]
    fn the_air_captures_decode_with_no_bad_params() {
        let mut compactions = 0;
        for name in AIR_CAPTURE_NAMES {
            for line in decode_capture(air_capture(name)).1 {
                let line = line.unwrap_or_else(|e| panic!("{name}: {e:?}"));
                assert!(!matches!(line, Decoded::Bad(_)), "{name}: {line:?}");
                if let Decoded::Update(Update::Compaction(_)) = line {
                    compactions += 1;
                }
            }
        }
        assert_eq!(compactions, 3, "the compact run's three updates");
    }

    fn air(key: &str, value: Value) -> Value {
        json!({"jetbrains": {"air": {"version": 1, key: value}}})
    }

    fn items_of(update: Value) -> Vec<ToolItemForm> {
        let Ok(SessionUpdate { update: Update::ToolChanged(change), .. }) =
            session_update(json!({"sessionId": "s", "update": update}))
        else {
            panic!("not a tool update");
        };
        match change.detail.content {
            Patch::Set(items) => items,
            Patch::Keep | Patch::Clear => Vec::new(),
        }
    }

    #[test]
    fn a_diff_items_patch_is_patched_unavailable_or_absent() {
        let item = |meta: Option<Value>| {
            let mut item = json!({"type": "diff", "path": "/w/a.txt", "oldText": "1\n", "newText": "2\n"});
            if let Some(meta) = meta {
                item["_meta"] = meta;
            }
            items_of(json!({"sessionUpdate": "tool_call_update", "toolCallId": "c", "content": [item]}))
        };
        assert_eq!(
            item(Some(air("diffPatch", json!({"version": 1, "format": "git_patch", "text": "P"})))),
            [ToolItemForm::Patched { path: "/w/a.txt".into(), patch: "P".into() }]
        );
        for unread in [
            air("diffPatch", json!({"version": 2, "format": "git_patch", "text": "P"})),
            air("diffPatch", json!({"version": 1, "format": "other", "text": "P"})),
            air("diffPatch", json!({"version": 1, "format": "git_patch", "text": "x".repeat(MAX_PATCH + 1)})),
        ] {
            assert_eq!(item(Some(unread)), [ToolItemForm::Unavailable { path: "/w/a.txt".into() }]);
        }
        // Without the record, or with other `_meta`, the texts as before.
        for meta in [None, Some(json!({"claudeCode": {}}))] {
            assert_eq!(
                item(meta),
                [ToolItemForm::RawDiff { path: "/w/a.txt".into(), old: Some("1\n".into()), new: "2\n".into() }]
            );
        }
    }

    #[test]
    fn a_permissions_presentation_is_read_from_the_requests_own_meta() {
        let request = |meta: Value| {
            permission_request(json!({"sessionId": "s", "options": [], "_meta": meta,
                "toolCall": {"toolCallId": "c", "_meta": air("permission", json!({"version": 1, "title": "Not this"}))}}))
            .map(|request| request.presentation)
        };
        assert_eq!(
            request(air("permission", json!({"version": 1, "title": "Ready to code?", "description": "d"}))),
            Ok(AirRecord::Read(Presentation { title: "Ready to code?".into(), description: Some("d".into()) }))
        );
        assert_eq!(request(json!({})), Ok(AirRecord::Absent));
        assert!(matches!(request(air("permission", json!({"version": 2, "title": "T"}))), Ok(AirRecord::Unread { .. })));
    }

    #[test]
    fn a_tool_calls_hint_is_read_from_a_call_and_an_update() {
        let hint = |update: Value| match session_update(json!({"sessionId": "s", "update": update})) {
            Ok(SessionUpdate { update: Update::ToolCall(call), .. }) => call.detail.hint,
            Ok(SessionUpdate { update: Update::ToolChanged(change), .. }) => change.detail.hint,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            hint(json!({"sessionUpdate": "tool_call", "toolCallId": "c", "title": "t",
                "_meta": air("mcp", json!({"server": "s", "tool": "t"}))})),
            Some(ToolHint::Mcp { server: "s".into(), tool: "t".into() })
        );
        assert_eq!(
            hint(json!({"sessionUpdate": "tool_call_update", "toolCallId": "c",
                "_meta": air("commandTitle", json!("Run the tests"))})),
            Some(ToolHint::Command { description: "Run the tests".into() })
        );
        assert_eq!(hint(json!({"sessionUpdate": "tool_call_update", "toolCallId": "c"})), None);
        assert_eq!(
            hint(json!({"sessionUpdate": "tool_call_update", "toolCallId": "c", "_meta": air("commandTitle", json!(1))})),
            None
        );
    }

    #[test]
    fn options_read_their_recommendation_efforts_and_mode_kinds() {
        let result = new_session_result(json!({"sessionId": "s",
            "modes": {"currentModeId": "default", "availableModes": [
                {"id": "default", "name": "Manual", "_meta": air("kind", json!("standard"))},
                {"id": "yolo", "name": "Bypass", "_meta": air("kind", json!("full_access"))},
                {"id": "odd", "name": "Odd", "_meta": air("kind", json!("sideways"))}]},
            "configOptions": [{"id": "model", "name": "Model", "category": "model", "type": "select",
                "currentValue": "opus", "_meta": air("recommendedValue", json!("opus")),
                "options": [
                    {"value": "opus", "name": "Opus", "_meta": air("reasoningEfforts", json!({"values": ["low", "high"], "recommended": "high"}))},
                    {"value": "haiku", "name": "Haiku"}]}]}))
        .expect("decoded");
        let options = result.offered.options;
        let model = &options.iter().find(|offered| offered.option.id == "model").expect("model").option;
        assert_eq!(model.recommended.as_deref(), Some("opus"));
        let OptionControl::Select { choices, .. } = &model.kind else {
            panic!("{model:?}");
        };
        assert_eq!(
            choices[0].efforts,
            Some(ChoiceEfforts { values: vec!["low".into(), "high".into()], recommended: "high".into() })
        );
        assert_eq!(choices[1].efforts, None);
        let mode = options.iter().find(|offered| offered.option.category == OptionCategory::Mode).expect("modes");
        let OptionControl::Select { choices, .. } = &mode.option.kind else {
            panic!("{mode:?}");
        };
        let kinds: Vec<Option<ModeKind>> = choices.iter().map(|choice| choice.mode).collect();
        assert_eq!(kinds, [Some(ModeKind::Standard), Some(ModeKind::FullAccess), None]);
    }

    #[test]
    fn a_commands_skill_mark_is_read() {
        let Ok(SessionUpdate { update: Update::Commands { commands, .. }, .. }) = session_update(json!({"sessionId": "s",
            "update": {"sessionUpdate": "available_commands_update", "availableCommands": [
                {"name": "pdf", "description": "PDFs",
                 "_meta": {"jetbrains": {"air": {"version": 1, "kind": "skill", "skillPath": "/s/pdf"}}}},
                {"name": "compact", "description": "Compacts"}]}}))
        else {
            panic!("not commands");
        };
        assert_eq!(commands[0].skill, Some(SkillMark { path: "/s/pdf".into() }));
        assert_eq!(commands[1].skill, None);
    }

    #[test]
    fn compaction_updates_and_chunks_decode() {
        let decoded = |update: Value| session_update(json!({"sessionId": "s", "update": update})).map(|u| u.update);
        let Ok(Update::Compaction(form)) = decoded(json!({"sessionUpdate": "compaction_update", "compactionId": "c1",
            "status": "completed", "summary": [{"type": "text", "text": "S"}], "error": null,
            "_meta": air("contextCompaction", json!({"version": 1, "trigger": "automatic", "preTokens": 9}))}))
        else {
            panic!("not a compaction");
        };
        assert_eq!(form.compaction, "c1");
        assert_eq!(form.status, CompactionStatus::Completed);
        assert_eq!(form.summary, Patch::Set(vec![Content::Text("S".into())]));
        assert_eq!(form.error, Patch::Clear);
        assert!(matches!(&form.facts, AirRecord::Read(facts) if facts.before == Some(9) && facts.after.is_none()));
        // No summary keeps it; an empty one clears; an unknown status keeps
        // its name.
        let Ok(Update::Compaction(form)) =
            decoded(json!({"sessionUpdate": "compaction_update", "compactionId": "c1", "status": "paused", "summary": []}))
        else {
            panic!("not a compaction");
        };
        assert_eq!(form.status, CompactionStatus::Other { name: "paused".into() });
        assert_eq!((form.summary, form.error, form.facts), (Patch::Clear, Patch::Keep, AirRecord::Absent));
        assert_eq!(
            decoded(json!({"sessionUpdate": "compaction_summary_chunk", "compactionId": "c1",
                "content": {"type": "text", "text": "more"}})),
            Ok(Update::CompactionChunk { compaction: "c1".into(), content: Content::Text("more".into()) })
        );
        // One without its id is malformed.
        assert!(decoded(json!({"sessionUpdate": "compaction_update", "status": "completed"})).is_err());
    }

    fn suggestions(value: Value) -> Option<Option<String>> {
        standard_suggestion(&json!({"sessionUpdate": "prompt_suggestions_update", "suggestions": value}))
    }

    fn prompt(blocks: Value) -> Value {
        json!({"prompt": blocks})
    }

    #[test]
    fn the_standard_prediction_is_the_first_one_not_blank() {
        let text = |text: &str| json!({"type": "text", "text": text});
        assert_eq!(
            suggestions(json!([prompt(json!([text("  ")])), prompt(json!([text("Run "), text("tests")]))])),
            Some(Some("Run tests".into()))
        );
        // A block that isn't text is skipped.
        assert_eq!(
            suggestions(json!([prompt(json!([{"type": "image", "data": "", "mimeType": "image/png"}, text("Go")]))])),
            Some(Some("Go".into()))
        );
        assert_eq!(suggestions(json!([])), Some(None));
        let long = suggestions(json!([prompt(json!([text(&"é".repeat(MAX_SUGGESTION))]))])).flatten().expect("a text");
        assert!(long.len() <= MAX_SUGGESTION && long.chars().all(|c| c == 'é'));
        // Any other shape is ignored.
        for odd in [json!({"a": 1}), json!("x"), json!([{"text": "no prompt"}]), json!([prompt(json!("x"))])] {
            assert_eq!(suggestions(odd.clone()), None, "{odd}");
        }
        assert_eq!(standard_suggestion(&json!({"sessionUpdate": "prompt_suggestions_update"})), None);
        // Through the decoder: ignored by kind, never malformed.
        let decoded = session_update(json!({"sessionId": "s", "update": {"sessionUpdate": "prompt_suggestions_update", "suggestions": 7}}));
        assert!(matches!(decoded.map(|u| u.update), Ok(Update::Ignored { .. })));
        let decoded = session_update(json!({"sessionId": "s", "update": {"sessionUpdate": "prompt_suggestions_update",
            "suggestions": [prompt(json!([text("Go")]))]}}));
        assert_eq!(
            decoded.map(|u| u.update),
            Ok(Update::Suggested { text: Some("Go".into()), from: SuggestionForm::Standard })
        );
    }

    /// A property test: the standard prediction's reader, over arbitrary
    /// JSON, never panics and never returns a text past its bound.
    #[test]
    fn the_prediction_reader_takes_any_json() {
        fn arbitrary(rng: &mut XorShift, depth: usize) -> Value {
            match rng.below(if depth == 0 { 4 } else { 7 }) {
                0 => Value::Null,
                1 => json!(rng.below(2) == 0),
                2 => json!(rng.below(1000)),
                3 => json!(["text", "prompt", "type", " ", "\u{1b}x", "suggestions"][rng.below(6)].repeat(rng.below(3000))),
                4 => Value::Array((0..rng.below(4)).map(|_| arbitrary(rng, depth - 1)).collect()),
                _ => {
                    let keys = ["type", "text", "prompt", "suggestions", "x"];
                    Value::Object(
                        (0..rng.below(4))
                            .map(|_| (keys[rng.below(keys.len())].to_owned(), arbitrary(rng, depth - 1)))
                            .collect(),
                    )
                }
            }
        }
        let mut rng = XorShift(0x2545_f491_4f6c_dd1d);
        for _ in 0..20_000 {
            let mut update = arbitrary(&mut rng, 4);
            if rng.below(2) == 0 {
                update = json!({"suggestions": [{"prompt": [{"type": "text", "text": arbitrary(&mut rng, 1)}, arbitrary(&mut rng, 2)]}, arbitrary(&mut rng, 3)]});
            }
            if let Some(Some(text)) = standard_suggestion(&update) {
                assert!(text.len() <= MAX_SUGGESTION && !text.trim().is_empty());
            }
            let _ = session_update(json!({"sessionId": "s", "update": {"sessionUpdate": "prompt_suggestions_update", "suggestions": update}}));
        }
    }

    // --- cursors and message ids (agents-air-session-management) --------

    /// The captures R1 (cursors), R2 (rewind) and R3 (fork) of
    /// `agents-air-session-management` (its design's "Capture results").
    pub(crate) const SESSION_CAPTURES: [(&str, &[u8]); 23] = [
        ("antigravity-1.5.27-air-fork", include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.27-air-fork.log")),
        ("antigravity-1.5.27-air-fork-load-1", include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.27-air-fork-load-1.log")),
        ("antigravity-1.5.27-air-fork-load-2", include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.27-air-fork-load-2.log")),
        ("claude-agent-acp-0.117.1-air-cursors", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-cursors.log")),
        ("claude-agent-acp-0.117.1-air-cursors-load", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-cursors-load.log")),
        ("claude-agent-acp-0.117.1-air-cursors-nocursors", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-cursors-nocursors.log")),
        ("claude-agent-acp-0.117.1-air-cursors-nocursors-load", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-cursors-nocursors-load.log")),
        ("claude-agent-acp-0.117.1-air-fork", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-fork.log")),
        ("claude-agent-acp-0.117.1-air-fork-load-1", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-fork-load-1.log")),
        ("claude-agent-acp-0.117.1-air-fork-load-2", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-fork-load-2.log")),
        ("claude-agent-acp-0.117.1-air-rewind", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-rewind.log")),
        ("claude-agent-acp-0.117.1-air-rewind-background", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-rewind-background.log")),
        ("claude-agent-acp-0.117.1-air-rewind-busy", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-rewind-busy.log")),
        ("claude-agent-acp-0.117.1-air-rewind-compaction", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-rewind-compaction.log")),
        ("codex-acp-2.14.0-air-cursors", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-cursors.log")),
        ("codex-acp-2.14.0-air-cursors-load", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-cursors-load.log")),
        ("codex-acp-2.14.0-air-fork", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-fork.log")),
        ("codex-acp-2.14.0-air-fork-load-1", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-fork-load-1.log")),
        ("codex-acp-2.14.0-air-fork-load-2", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-fork-load-2.log")),
        ("codex-acp-2.14.0-air-rewind", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-rewind.log")),
        ("codex-acp-2.14.0-air-rewind-background", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-rewind-background.log")),
        ("codex-acp-2.14.0-air-rewind-busy", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-rewind-busy.log")),
        ("copilot-1.0.124-air-fork", include_bytes!("../../../tests/fixtures/acp/copilot-1.0.124-air-fork.log")),
    ];

    /// The captures R4 (index) and R6 (others) of
    /// `agents-air-session-management`.
    pub(crate) const INDEX_CAPTURES: [(&str, &[u8]); 10] = [
        ("antigravity-1.5.27-air-others", include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.27-air-others.log")),
        ("claude-agent-acp-0.117.1-air-index", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-index.log")),
        ("claude-agent-acp-0.117.1-air-index-load-archived", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-index-load-archived.log")),
        ("claude-agent-acp-0.117.1-air-index-running", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-index-running.log")),
        ("claude-agent-acp-0.117.1-air-index-setup", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-index-setup.log")),
        ("codex-acp-2.14.0-air-index", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-index.log")),
        ("codex-acp-2.14.0-air-index-load-archived", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-index-load-archived.log")),
        ("codex-acp-2.14.0-air-index-running", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-index-running.log")),
        ("codex-acp-2.14.0-air-index-setup", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-index-setup.log")),
        ("copilot-1.0.124-air-others", include_bytes!("../../../tests/fixtures/acp/copilot-1.0.124-air-others.log")),
    ];

    /// Each line of a capture from the agent that answers a request, with
    /// the method and params of the request it answers.
    fn answers(bytes: &[u8]) -> Vec<(String, Value, Value)> {
        let mut sent: HashMap<String, (String, Value)> = HashMap::new();
        let mut answers = Vec::new();
        for (direction, line) in capture_lines(bytes) {
            let Ok(line) = serde_json::from_slice::<Value>(line) else {
                continue;
            };
            let id = line.get("id").map(Value::to_string).unwrap_or_default();
            match (direction, line["method"].as_str()) {
                ("c>a", Some(method)) => {
                    sent.insert(id, (method.to_owned(), line["params"].clone()));
                }
                ("a>c", None) => {
                    if let Some((method, params)) = sent.get(&id) {
                        answers.push((method.clone(), params.clone(), line));
                    }
                }
                _ => {}
            }
        }
        answers
    }

    /// Task 2.3 against every captured `initialize` answer (decision 2):
    /// Claude and Codex declare all four names and fork, Antigravity forks
    /// with no AIR, and Copilot neither.
    #[test]
    fn the_captured_agents_declare_as_designed() {
        let mut read = 0;
        for (name, bytes) in SESSION_CAPTURES.iter().chain(INDEX_CAPTURES.iter()) {
            for decoded in decode_capture(bytes).1 {
                let Ok(Decoded::Initialized(initialized)) = decoded else {
                    continue;
                };
                let all = AgentAir { index: true, archive: true, rename: true, rewind: true, goal: None };
                let wanted = if name.starts_with("claude") || name.starts_with("codex") {
                    (all, true)
                } else if name.starts_with("antigravity") {
                    (AgentAir::default(), true)
                } else {
                    (AgentAir::default(), false)
                };
                // The goal's control is `agents-air-background-work`'s, read
                // against its own captures.
                let air = AgentAir { goal: None, ..initialized.air };
                assert_eq!((air, initialized.forks), wanted, "{name}");
                read += 1;
            }
        }
        assert_eq!(read, SESSION_CAPTURES.len() + INDEX_CAPTURES.len());
    }

    /// `agents-air-background-work` task 2.1 against the captures: each
    /// agent's goal control, every goal snapshot and its clear, the
    /// backgrounded calls, a child's parent tool use and the plan file.
    #[test]
    fn the_captured_background_records_read() {
        use crate::acp::air::GoalControl;
        let (mut snapshots, mut cleared, mut backgrounded, mut parents, mut plan_files) = (0, 0, 0, 0, 0);
        let mut controls = Vec::new();
        for (name, bytes) in [
            ("claude-goal", &include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-goal.log")[..]),
            ("codex-goal", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-goal-codex.log")),
            ("claude-bash", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-bg-bash.log")),
            ("codex-terminal", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-bg-terminal.log")),
            ("claude-child", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-subagent-child.log")),
            ("claude-plan", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-plan.log")),
        ] {
            for decoded in decode_capture(bytes).1 {
                match decoded {
                    Ok(Decoded::Initialized(init)) => controls.push((name, init.air.goal)),
                    Ok(Decoded::Update(Update::SessionInfo(info))) => match info.goal {
                        AirRecord::Read(Some(snapshot)) => {
                            assert_eq!(snapshot.goal.objective, "Make notes.txt list three fruits", "{name}");
                            assert_eq!(snapshot.updated.is_some(), name == "codex-goal", "{name}");
                            snapshots += 1;
                        }
                        AirRecord::Read(None) => cleared += 1,
                        AirRecord::Absent => {}
                        AirRecord::Unread { why } => panic!("{name}: {why:?}"),
                    },
                    Ok(Decoded::Update(Update::ToolCall(ToolCall { detail, .. }) | Update::ToolChanged(ToolChange { detail, .. }))) => {
                        backgrounded += usize::from(detail.backgrounded);
                        parents += usize::from(detail.parent.as_deref().is_some_and(|id| id.starts_with("toolu_")));
                        plan_files += usize::from(detail.plan_file.as_deref().is_some_and(|path| path.ends_with(".md")));
                    }
                    Ok(_) => {}
                    Err(e) => panic!("{name}: {e:?}"),
                }
            }
        }
        let claude = Some(GoalControl { pause: false, resume: false, clear: true });
        let codex = Some(GoalControl { pause: true, resume: true, clear: true });
        for (name, control) in &controls {
            let wanted = if name.starts_with("codex") { codex } else { claude };
            assert_eq!(*control, wanted, "{name}");
        }
        assert_eq!(controls.len(), 6);
        assert!(snapshots >= 6 && cleared >= 2, "{snapshots} {cleared}");
        // B1's and B10's markers, the child capture's one call (its other
        // parent is on a `config_option_update`), and the plan's
        // ExitPlanMode.
        assert_eq!((backgrounded, parents), (2, 1));
        assert!(plan_files >= 1, "{plan_files}");
    }

    /// Task 2.3 against R4's rows (decision 8): every Claude row has a
    /// state, `running` among them, and no Codex row has one; every row of
    /// theirs has its last prompt; an archived list's rows are archived and
    /// a plain list's aren't.
    #[test]
    fn the_captured_rows_read_their_air_records() {
        let (mut claude, mut codex, mut archived) = (0, 0, 0);
        let mut running = false;
        for (name, bytes) in INDEX_CAPTURES {
            for (method, params, answer) in answers(bytes) {
                if method != "session/list" || answer.get("result").is_none() {
                    continue;
                }
                let listing = list_result(&answer["result"]).unwrap_or_else(|e| panic!("{name}: {e:?}"));
                assert_eq!(listing.unreadable(), 0, "{name}");
                let asked_archived = params.pointer("/_meta/jetbrains/air/list/archived") == Some(&json!("archived"));
                for row in listing.conversations() {
                    if name.starts_with("claude") {
                        assert!(row.air.state.is_some(), "{name}: {row:?}");
                        running |= row.air.state == Some(brindle_remote_protocol::client::RowState::Running);
                        claude += 1;
                    } else if name.starts_with("codex") {
                        assert_eq!(row.air.state, None, "{name}: {row:?}");
                        codex += 1;
                    } else {
                        continue;
                    }
                    assert!(row.air.prompted.is_some(), "{name}: {row:?}");
                    assert_eq!(row.air.archived, asked_archived, "{name}: {row:?}");
                    archived += usize::from(row.air.archived);
                }
            }
        }
        assert!(claude > 3 && codex > 3 && archived >= 2 && running, "{claude} {codex} {archived} {running}");
    }

    /// Task 2.3 against R2's rewind answers (decision 4): each reads as
    /// the design lists; a made-up cursor's is a JSON-RPC error, not a
    /// result.
    #[test]
    fn the_captured_rewind_answers_read() {
        use crate::acp::air::{RewindAnswer, RewindRefusal, rewind_answer};
        let mut seen = Vec::new();
        for (name, bytes) in SESSION_CAPTURES.iter().filter(|(name, _)| name.contains("-rewind")) {
            for (method, params, answer) in answers(bytes) {
                if method != "_session/rewind" {
                    continue;
                }
                let made_up = params["cursorId"].as_str().is_some_and(|id| id.contains("00000000-0000"));
                match answer.get("result") {
                    Some(result) => {
                        assert!(!made_up, "{name}");
                        let agent = if name.starts_with("claude") { "claude" } else { "codex" };
                        seen.push((agent, rewind_answer(result)));
                    }
                    None => assert_eq!(answer["error"]["code"], json!(-32602), "{name}"),
                }
            }
        }
        for wanted in [
            RewindAnswer::Rewound,
            RewindAnswer::Refused(RewindRefusal::Busy),
            RewindAnswer::Refused(RewindRefusal::BackgroundWork),
            RewindAnswer::Refused(RewindRefusal::BeforeCompaction),
        ] {
            assert!(seen.iter().any(|(_, answer)| *answer == wanted), "{wanted:?}: {seen:?}");
        }
        assert!(
            seen.iter().all(|(_, answer)| !matches!(answer, RewindAnswer::Refused(RewindRefusal::Other { .. }))),
            "{seen:?}"
        );
        for agent in ["claude", "codex"] {
            assert!(seen.iter().any(|(who, answer)| *who == agent && *answer == RewindAnswer::Rewound), "{agent}");
        }
    }

    /// Task 0.1's captures of `_session/steering`.
    const STEERING_CAPTURES: [(&str, &[u8]); 4] = [
        (
            "claude-agent-acp-0.119.2-steering",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.119.2-steering.log"),
        ),
        (
            "claude-agent-acp-0.119.2-steering-permission",
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.119.2-steering-permission.log"),
        ),
        (
            "codex-acp-2.17.0-steering",
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.17.0-steering.log"),
        ),
        (
            "copilot-1.0.129-steering",
            include_bytes!("../../../tests/fixtures/acp/copilot-1.0.129-steering.log"),
        ),
    ];

    /// OpenSpec change `agents-prompt-ghost-text-send-now`, task 2.1: the
    /// agents that take steering say so, by `true` alone, in the
    /// `initialize` answer's own `_meta`; Copilot from 1.0.125, and
    /// Antigravity never.
    #[test]
    fn the_captured_initialize_answers_say_which_agents_take_steering() {
        let mut read = 0;
        for (name, bytes) in
            CAPTURES.iter().chain(LIST_CAPTURES.iter()).chain(STEERING_CAPTURES.iter()).chain(SESSION_CAPTURES.iter())
        {
            for answer in initialize_answers(bytes) {
                let sent = answer.pointer("/_meta/steering/supported") == Some(&json!(true));
                let Ok(initialized) = initialize_result(answer) else { continue };
                assert_eq!(initialized.steering, sent, "{name}");
                let copilot = initialized.agent.as_ref().filter(|agent| agent.name == "Copilot").map(|agent| {
                    agent.version.rsplit('.').next().and_then(|patch| patch.parse::<u32>().ok()).unwrap_or_default()
                });
                let expected = match copilot {
                    Some(patch) => patch >= 125,
                    None => name.starts_with("claude-agent-acp") || name.starts_with("codex-acp"),
                };
                assert_eq!(sent, expected, "{name}");
                read += 1;
            }
        }
        assert!(read > 20, "{read}");
        let steering = |meta: Value| {
            initialize_result(json!({"protocolVersion": 1, "agentCapabilities": {}, "_meta": meta})).unwrap().steering
        };
        assert!(steering(json!({"steering": {"supported": true}})));
        for meta in [
            json!(null),
            json!({}),
            json!({"steering": true}),
            json!({"steering": {}}),
            json!({"steering": {"supported": false}}),
            json!({"steering": {"supported": "true"}}),
            json!({"steering": {"supported": 1}}),
        ] {
            assert!(!steering(meta.clone()), "{meta}");
        }
        // Among the capabilities it isn't the adapters' declaration.
        let inside = json!({"protocolVersion": 1, "agentCapabilities": {"_meta": {"steering": {"supported": true}}}});
        assert!(!initialize_result(inside).unwrap().steering);
    }

    /// `agents-brindle-instructions`, decision 1: of the captured agents
    /// only Antigravity takes text added to its instructions, by `true`
    /// alone, whatever name the agent gives itself.
    #[test]
    fn only_antigravitys_captured_answers_take_instructions() {
        let (mut takes, mut others) = (0, 0);
        for (name, bytes) in
            CAPTURES.iter().chain(LIST_CAPTURES.iter()).chain(STEERING_CAPTURES.iter()).chain(SESSION_CAPTURES.iter())
        {
            for answer in initialize_answers(bytes) {
                let Ok(initialized) = initialize_result(answer) else { continue };
                assert_eq!(initialized.instructions, name.starts_with("antigravity"), "{name}");
                *(if initialized.instructions { &mut takes } else { &mut others }) += 1;
            }
        }
        assert!(takes > 3 && others > 15, "{takes} {others}");

        let read = |capabilities: Value, name: &str| {
            let answer = json!({"protocolVersion": 1, "agentCapabilities": capabilities,
                "agentInfo": {"name": name, "version": "1"}});
            initialize_result(answer).unwrap().instructions
        };
        let with = |prompt: Value| json!({"_meta": {"antigravity": {"systemPrompt": prompt}}});
        assert!(read(with(json!({"append": true})), "another agent"));
        for prompt in [json!(null), json!(true), json!({}), json!({"append": false}), json!({"append": "true"}), json!({"append": {}})] {
            assert!(!read(with(prompt.clone()), "Antigravity ACP Server"), "{prompt}");
        }
        assert!(!read(json!({}), "Antigravity ACP Server"));
        // ACP's own field, which Claude and Codex advertise.
        assert!(!read(json!({"sessionCapabilities": {"systemPrompt": {}}}), "codex-acp"));
    }

    /// The same task: each captured answer reads, by whether a turn could
    /// take the message, and anything else is an error, never a guess.
    #[test]
    fn the_captured_steering_answers_read_and_an_unknown_outcome_is_an_error() {
        let mut seen = Vec::new();
        for (name, bytes) in STEERING_CAPTURES {
            for (method, _, answer) in answers(bytes) {
                if method == "_session/steering" {
                    seen.push((name, steering_result(&answer["result"]).expect("an outcome")));
                }
            }
        }
        assert_eq!(
            seen,
            [
                ("claude-agent-acp-0.119.2-steering", Steered::Injected),
                ("claude-agent-acp-0.119.2-steering", Steered::PromptRequired),
                ("claude-agent-acp-0.119.2-steering-permission", Steered::Injected),
                ("codex-acp-2.17.0-steering", Steered::Injected),
                ("codex-acp-2.17.0-steering", Steered::PromptRequired),
                ("copilot-1.0.129-steering", Steered::Injected),
            ]
        );
        for bad in [
            json!(null),
            json!([]),
            json!("injected"),
            json!({}),
            json!({"outcome": null}),
            json!({"outcome": 1}),
            json!({"outcome": "Injected"}),
            json!({"outcome": "startedTurn"}),
            json!({"outcome": {"injected": true}}),
        ] {
            assert!(steering_result(&bad).is_err(), "{bad}");
        }
    }

    /// `agents-messaged-line-from-call`, decision 5, against the captures of
    /// Claude, Codex, and Copilot (Antigravity sends no ids): every chunk of
    /// a message has its one id, so another id is another message, and one
    /// never comes back after another took its place.
    #[test]
    fn the_captured_agents_give_each_message_one_id() {
        let logs = CAPTURES
            .iter()
            .chain(LIST_CAPTURES.iter())
            .chain(ATTACH_CAPTURES.iter())
            .chain(ELICITATION_CAPTURES.iter())
            .chain(SESSION_CAPTURES.iter())
            .chain(INDEX_CAPTURES.iter())
            .chain(STEERING_CAPTURES.iter());
        let mut totals: std::collections::BTreeMap<&str, (usize, usize)> = Default::default();
        for (name, log) in logs {
            // Per session and kind, the ids in the order they came.
            let mut seen: std::collections::BTreeMap<(String, String), Vec<String>> = Default::default();
            for line in log.split(|b| *b == b'\n').filter_map(|line| line.strip_prefix(b"a>c\t")) {
                let Ok(message) = serde_json::from_slice::<Value>(line) else { continue };
                let update = &message["params"]["update"];
                let (Some(kind), Some(id)) = (update["sessionUpdate"].as_str(), update["messageId"].as_str()) else {
                    continue;
                };
                let session = message["params"]["sessionId"].as_str().unwrap_or_default();
                let seen = seen.entry((session.to_owned(), kind.to_owned())).or_default();
                let total = totals.entry(name.split('-').next().unwrap_or(name)).or_default();
                total.0 += 1;
                if seen.last().is_none_or(|last| last != id) {
                    assert!(!seen.iter().any(|own| own == id), "{name}: {id} came back");
                    seen.push(id.to_owned());
                    total.1 += 1;
                }
            }
        }
        for agent in ["claude", "codex", "copilot"] {
            let (chunks, ids) = totals.get(agent).copied().unwrap_or_default();
            assert!(ids > 1 && ids * 2 < chunks, "{agent}: {ids} ids over {chunks} chunks");
        }
        assert!(!totals.contains_key("antigravity") && !totals.contains_key("agy"), "{totals:?}");
    }

    /// Task 2.2 against the captures: every `cursor_update` reads, with its
    /// capabilities an object; each anchor is one of the three the
    /// captures send, and names an entity the same log sent before it (a
    /// chunk's `messageId` or a compaction's id); every replayed user
    /// message has its `messageId`; and the agents that send no cursors
    /// (Claude without `session.cursors`, Antigravity, Copilot) send none.
    #[test]
    fn the_captured_cursors_and_message_ids_read() {
        let mut totals = (0, 0, 0);
        for (name, bytes) in SESSION_CAPTURES {
            let mut seen = std::collections::BTreeSet::new();
            let (mut cursors, mut anchored, mut users) = (0, 0, 0);
            for decoded in decode_capture(bytes).1 {
                let Ok(Decoded::Update(update)) = decoded else {
                    continue;
                };
                match update {
                    Update::UserChunk { message, .. } => {
                        users += 1;
                        if name.contains("-load") && !name.starts_with("antigravity") {
                            assert!(message.is_some(), "{name}: a replayed user message without its id");
                        }
                        seen.extend(message);
                    }
                    Update::AgentChunk { message, .. } | Update::ThoughtChunk { message, .. } => seen.extend(message),
                    Update::Compaction(form) => {
                        seen.insert(form.compaction);
                    }
                    Update::Cursor(cursor) => {
                        cursors += 1;
                        assert!(matches!(cursor.uses, Patch::Set(CursorUses { fork: true, .. })), "{name}: {cursor:?}");
                        let Some(anchor) = cursor.anchor else {
                            continue;
                        };
                        anchored += 1;
                        assert!(
                            matches!(
                                (anchor.kind, anchor.position),
                                (AnchorKind::AgentMessage, Position::After)
                                    | (AnchorKind::UserMessage, Position::Before)
                                    | (AnchorKind::Compaction, Position::After)
                            ),
                            "{name}: {anchor:?}"
                        );
                        // A replayed `before:` cursor follows the user
                        // message it sits before.
                        assert!(seen.contains(&anchor.id), "{name}: {anchor:?} names nothing sent before it");
                    }
                    Update::ToolCall(_)
                    | Update::Notice(_)
                    | Update::ToolChanged(_)
                    | Update::SessionInfo(_)
                    | Update::Commands { .. }
                    | Update::Options(_)
                    | Update::Current { .. }
                    | Update::Usage(_)
                    | Update::Plan(_)
                    | Update::CompactionChunk { .. }
                    | Update::Suggested { .. }
                    | Update::SubagentSpawned(_)
                    | Update::SubagentState { .. }
                    | Update::TaskSpawned(_)
                    | Update::TaskProgress(_)
                    | Update::TaskState { .. }
                    | Update::Unreadable { .. }
                    | Update::Ignored { .. } => {}
                }
            }
            if name.contains("nocursors") || name.starts_with("antigravity") || name.starts_with("copilot") {
                assert_eq!(cursors, 0, "{name}");
            } else if name.ends_with("-air-cursors") || name.ends_with("-air-cursors-load") || name.ends_with("-air-fork") {
                assert!(cursors > 0 && anchored > 0, "{name}: {cursors} cursors, {anchored} anchored");
            }
            totals.0 += cursors;
            totals.1 += anchored;
            totals.2 += users;
        }
        assert!(totals.0 >= 20 && totals.1 >= 10 && totals.2 >= 5, "{totals:?}");
    }

    /// The forms the captures don't hold, read as the RFD gives them:
    /// capabilities left out keep, `null` clears, an object replaces (a
    /// capability that isn't an object doesn't count); every anchor type;
    /// an anchor that can't be placed is none; and a cursor without a
    /// readable id, or with capabilities of another type, is ignored.
    #[test]
    fn a_cursor_update_reads_as_the_rfd_gives_it() {
        let read = |update: Value| {
            let mut update = update;
            update["sessionUpdate"] = json!("cursor_update");
            session_update(json!({"sessionId": "s", "update": update})).map(|u| u.update)
        };
        let cursor = |anchor: Option<Anchor>, uses: Patch<CursorUses>| {
            Ok(Update::Cursor(Cursor { id: "c1".into(), anchor, uses }))
        };
        assert_eq!(read(json!({"cursorId": "c1"})), cursor(None, Patch::Keep));
        assert_eq!(read(json!({"cursorId": "c1", "capabilities": null})), cursor(None, Patch::Clear));
        assert_eq!(
            read(json!({"cursorId": "c1", "capabilities": {"rewind": {}, "fork": true, "x": {}}})),
            cursor(None, Patch::Set(CursorUses { fork: false, rewind: true }))
        );
        assert_eq!(
            read(json!({"cursorId": "c1", "capabilities": {}})),
            cursor(None, Patch::Set(CursorUses::default()))
        );
        for (kind, field, form) in [
            ("user_message", "messageId", AnchorKind::UserMessage),
            ("agent_message", "messageId", AnchorKind::AgentMessage),
            ("agent_thought", "messageId", AnchorKind::AgentThought),
            ("session_message", "messageId", AnchorKind::SessionMessage),
            ("tool_call", "toolCallId", AnchorKind::ToolCall),
            ("compaction", "compactionId", AnchorKind::Compaction),
        ] {
            for (position, side) in [("before", Position::Before), ("after", Position::After)] {
                assert_eq!(
                    read(json!({"cursorId": "c1", "anchor": {"type": kind, field: "e1", "position": position}})),
                    cursor(Some(Anchor { kind: form, id: "e1".into(), position: side }), Patch::Keep),
                    "{kind} {position}"
                );
            }
        }
        for anchor in [
            json!({"type": "plan", "messageId": "e1", "position": "after"}),
            json!({"type": "tool_call", "messageId": "e1", "position": "after"}),
            json!({"type": "user_message", "messageId": "e1", "position": "inside"}),
            json!({"type": "user_message", "messageId": "e1"}),
            json!({"type": "user_message", "messageId": "", "position": "after"}),
            json!({"type": "user_message", "messageId": 7, "position": "after"}),
            json!({"type": "user_message", "messageId": "a\u{7}b", "position": "after"}),
            json!({"type": "user_message", "messageId": "x".repeat(MAX_CURSOR_ID + 1), "position": "after"}),
            json!("after"),
        ] {
            assert_eq!(read(json!({"cursorId": "c1", "anchor": anchor})), cursor(None, Patch::Keep), "{anchor}");
        }
        for update in [
            json!({}),
            json!({"cursorId": 7}),
            json!({"cursorId": ""}),
            json!({"cursorId": "x".repeat(MAX_CURSOR_ID + 1)}),
            json!({"cursorId": "c1", "capabilities": ["fork"]}),
            json!({"cursorId": "c1", "capabilities": "fork"}),
        ] {
            assert_eq!(read(update.clone()), Ok(Update::Ignored { kind: "cursor_update".into() }), "{update}");
        }
        assert_eq!(
            read(json!({"cursorId": "x".repeat(MAX_CURSOR_ID)})).map(|update| matches!(update, Update::Cursor(_))),
            Ok(true)
        );
    }

    /// A chunk's `messageId` is kept when readable and is none otherwise;
    /// the chunk stays either way.
    #[test]
    fn a_chunk_keeps_its_message_id() {
        let read = |kind: &str, id: Value| {
            session_update(json!({"sessionId": "s", "update": {"sessionUpdate": kind, "messageId": id,
                "content": {"type": "text", "text": "Hi"}}}))
            .map(|u| u.update)
        };
        let text = || Content::Text("Hi".into());
        assert_eq!(
            read("user_message_chunk", json!("u1")),
            Ok(Update::UserChunk { content: text(), message: Some("u1".into()) })
        );
        assert_eq!(
            read("agent_thought_chunk", json!("t1")),
            Ok(Update::ThoughtChunk { content: text(), message: Some("t1".into()) })
        );
        assert_eq!(
            read("agent_message_chunk", json!("a1")),
            Ok(Update::AgentChunk { content: text(), phase: None, message: Some("a1".into()) })
        );
        for id in [Value::Null, json!(7), json!(""), json!("a\nb"), json!("x".repeat(MAX_CURSOR_ID + 1))] {
            assert_eq!(
                read("user_message_chunk", id.clone()),
                Ok(Update::UserChunk { content: text(), message: None }),
                "{id}"
            );
        }
    }

    /// A property test: over arbitrary JSON in a `cursor_update`'s fields,
    /// the decoder never fails or panics; it gives a cursor exactly when
    /// the id is readable and the capabilities are an object, `null` or
    /// left out, and every id it keeps is within its bound with no control
    /// character.
    #[test]
    fn the_cursor_reader_takes_any_json() {
        fn arbitrary(rng: &mut XorShift, depth: usize) -> Value {
            let words = ["fork", "rewind", "before", "after", "user_message", "tool_call", "compaction", "", "\u{1b}", "c"];
            match rng.below(if depth == 0 { 4 } else { 7 }) {
                0 => Value::Null,
                1 => json!(rng.below(2) == 0),
                2 => json!(rng.below(1000)),
                3 => json!(words[rng.below(words.len())].repeat(rng.below(3) * rng.below(MAX_CURSOR_ID))),
                4 => Value::Array((0..rng.below(4)).map(|_| arbitrary(rng, depth - 1)).collect()),
                _ => {
                    let keys = ["type", "position", "messageId", "toolCallId", "compactionId", "fork", "rewind"];
                    Value::Object(
                        (0..rng.below(5))
                            .map(|_| (keys[rng.below(keys.len())].to_owned(), arbitrary(rng, depth - 1)))
                            .collect(),
                    )
                }
            }
        }
        let readable = |id: &str| !id.is_empty() && id.len() <= MAX_CURSOR_ID && !id.chars().any(char::is_control);
        let mut rng = XorShift(0x6a09_e667_f3bc_c908);
        let (mut cursors, mut anchors) = (0, 0);
        for _ in 0..20_000 {
            let mut update = Map::new();
            update.insert("sessionUpdate".into(), json!("cursor_update"));
            for key in ["cursorId", "capabilities", "anchor"] {
                if rng.below(4) != 0 {
                    update.insert(key.into(), arbitrary(&mut rng, 3));
                }
            }
            // Half the time, the shapes the captures send, with one part
            // arbitrary.
            if rng.below(2) == 0 {
                let types = ["user_message", "agent_message", "agent_thought", "session_message", "tool_call", "compaction", "plan"];
                let fields = ["messageId", "toolCallId", "compactionId"];
                update.insert("cursorId".into(), json!(format!("before:{}", rng.below(100))));
                let mut anchor = Map::new();
                anchor.insert("type".into(), json!(types[rng.below(types.len())]));
                anchor.insert(fields[rng.below(fields.len())].into(), json!(format!("m{}", rng.below(100))));
                anchor.insert("position".into(), json!(["before", "after"][rng.below(2)]));
                let keys = ["type", "position", "messageId", "toolCallId", "compactionId"];
                if rng.below(2) == 0 {
                    anchor.insert(keys[rng.below(keys.len())].into(), arbitrary(&mut rng, 2));
                }
                update.insert("anchor".into(), Value::Object(anchor));
            }
            let decoded = session_update(json!({"sessionId": "s", "update": Value::Object(update.clone())}));
            let Ok(SessionUpdate { update: decoded, .. }) = decoded else {
                panic!("{update:?}: {decoded:?}");
            };
            let wanted = update.get("cursorId").and_then(Value::as_str).is_some_and(readable)
                && matches!(update.get("capabilities"), None | Some(Value::Null | Value::Object(_)));
            match decoded {
                Update::Cursor(cursor) => {
                    assert!(wanted, "{update:?}");
                    assert!(readable(&cursor.id));
                    cursors += 1;
                    if let Some(anchor) = cursor.anchor {
                        assert!(readable(&anchor.id));
                        anchors += 1;
                    }
                }
                Update::Ignored { .. } => assert!(!wanted, "{update:?}"),
                other => panic!("{other:?}"),
            }
        }
        assert!(cursors > 1000 && anchors > 0, "{cursors} cursors, {anchors} anchors");
    }

    // --- background work (agents-air-background-work, tasks 2.2 and 2.3) -

    fn background_update(update: Value) -> Update {
        match session_update(json!({"sessionId": "s", "update": update.clone()})) {
            Ok(SessionUpdate { update, .. }) => update,
            Err(e) => panic!("{update}: {e:?}"),
        }
    }

    /// Task 2.2: the draft's spawn, with and without a prompt, and its
    /// four ends, another by its name; one that doesn't read is
    /// unreadable, never a bad line.
    #[test]
    fn a_subagents_spawn_and_end_read() {
        let spawn = json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": "c1", "name": "List files",
            "task": "List them", "prompt": "List the files", "capabilities": {}});
        assert_eq!(
            background_update(spawn.clone()),
            Update::SubagentSpawned(SpawnForm {
                child: "c1".into(),
                name: "List files".into(),
                task: "List them".into(),
                prompt: Some("List the files".into()),
            })
        );
        let mut codex = spawn.clone();
        codex.as_object_mut().map(|update| update.remove("prompt"));
        assert!(matches!(background_update(codex), Update::SubagentSpawned(SpawnForm { prompt: None, .. })));
        for (state, end) in [
            ("completed", ChildEnd::Completed),
            ("failed", ChildEnd::Failed),
            ("cancelled", ChildEnd::Cancelled),
            ("disconnected", ChildEnd::Disconnected),
            ("vanished", ChildEnd::Other { name: "vanished".into() }),
        ] {
            assert_eq!(
                background_update(json!({"sessionUpdate": "subagent_state_update", "subagentSessionId": "c1", "state": state})),
                Update::SubagentState { child: "c1".into(), end }
            );
        }
        let unreadable = |kind| Update::Unreadable { kind };
        for (key, value) in [("subagentSessionId", json!("")), ("subagentSessionId", json!(1)), ("name", json!(null)), ("task", json!(2)), ("prompt", json!(["p"]))] {
            let mut bad = spawn.clone();
            bad[key] = value;
            assert_eq!(background_update(bad.clone()), unreadable(BackgroundKind::SubagentSpawned), "{bad}");
        }
        for bad in [
            json!({"sessionUpdate": "subagent_state_update", "subagentSessionId": "c1"}),
            json!({"sessionUpdate": "subagent_state_update", "subagentSessionId": "c1", "state": ""}),
            json!({"sessionUpdate": "subagent_state_update", "state": "completed"}),
        ] {
            assert_eq!(background_update(bad.clone()), unreadable(BackgroundKind::SubagentState), "{bad}");
        }
    }

    /// Task 2.3: a task's spawn, progress and state, as decision 7 reads
    /// them: an unknown kind by its name, a missing `canStop` can't stop,
    /// an unknown state unreadable.
    #[test]
    fn a_tasks_spawn_progress_and_state_read() {
        let spawn = json!({"sessionUpdate": "async_task_spawned", "asyncTaskId": "b1", "name": "Ping", "taskType": "shell",
            "description": "Ping it", "showInTranscript": false, "canStop": true, "outputFilePath": "/t/b1.output", "toolCallId": "toolu_1"});
        assert_eq!(
            background_update(spawn.clone()),
            Update::TaskSpawned(TaskForm {
                id: "b1".into(),
                name: "Ping".into(),
                kind: TaskKind::Shell,
                description: Some("Ping it".into()),
                output: Some("/t/b1.output".into()),
                call: Some("toolu_1".into()),
                stoppable: true,
            })
        );
        for (name, kind) in [
            ("workflow", TaskKind::Workflow),
            ("monitor", TaskKind::Monitor),
            ("task", TaskKind::Task),
            ("turn", TaskKind::Turn),
            ("dream", TaskKind::Other { name: "dream".into() }),
        ] {
            let mut spawned = spawn.clone();
            spawned["taskType"] = json!(name);
            assert!(matches!(background_update(spawned), Update::TaskSpawned(form) if form.kind == kind), "{name}");
        }
        let bare = json!({"sessionUpdate": "async_task_spawned", "asyncTaskId": "b2", "name": "N", "taskType": "turn"});
        assert_eq!(
            background_update(bare),
            Update::TaskSpawned(TaskForm {
                id: "b2".into(),
                name: "N".into(),
                kind: TaskKind::Turn,
                description: None,
                output: None,
                call: None,
                stoppable: false,
            })
        );
        for (key, value) in [("asyncTaskId", json!("")), ("name", json!(1)), ("taskType", json!("")), ("canStop", json!("yes")), ("toolCallId", json!("")), ("description", json!({}))] {
            let mut bad = spawn.clone();
            bad[key] = value;
            assert_eq!(background_update(bad.clone()), Update::Unreadable { kind: BackgroundKind::TaskSpawned }, "{bad}");
        }
        assert_eq!(
            background_update(json!({"sessionUpdate": "async_task_progress", "asyncTaskId": "b1", "outputFilePath": "/t/o",
                "lastToolName": "Bash", "usage": {"tokens": 1}})),
            Update::TaskProgress(ProgressForm {
                id: "b1".into(),
                description: None,
                summary: None,
                output: Some("/t/o".into()),
                call: None,
            })
        );
        assert_eq!(
            background_update(json!({"sessionUpdate": "async_task_progress", "asyncTaskId": "b1", "description": "d",
                "summary": "s", "toolCallId": "toolu_2"})),
            Update::TaskProgress(ProgressForm {
                id: "b1".into(),
                description: Some("d".into()),
                summary: Some("s".into()),
                output: None,
                call: Some("toolu_2".into()),
            })
        );
        assert_eq!(
            background_update(json!({"sessionUpdate": "async_task_progress", "summary": "s"})),
            Update::Unreadable { kind: BackgroundKind::TaskProgress }
        );
        for (name, state) in [
            ("running", TaskState::Running),
            ("paused", TaskState::Paused),
            ("completed", TaskState::Completed),
            ("failed", TaskState::Failed),
            ("stopped", TaskState::Stopped),
        ] {
            assert_eq!(
                background_update(json!({"sessionUpdate": "async_task_state_update", "asyncTaskId": "b1", "state": name, "summary": "done"})),
                Update::TaskState { id: "b1".into(), state, summary: Some("done".into()) }
            );
        }
        for bad in [
            json!({"sessionUpdate": "async_task_state_update", "asyncTaskId": "b1", "state": "lost"}),
            json!({"sessionUpdate": "async_task_state_update", "asyncTaskId": "b1", "state": "exploded"}),
            json!({"sessionUpdate": "async_task_state_update", "asyncTaskId": "b1"}),
            json!({"sessionUpdate": "async_task_state_update", "asyncTaskId": "b1", "state": "completed", "summary": 3}),
        ] {
            assert_eq!(background_update(bad.clone()), Update::Unreadable { kind: BackgroundKind::TaskState }, "{bad}");
        }
    }

    /// Tasks 2.2 and 2.3 against the captures: every background-work
    /// update B1–B11 sent reads, with the fields each agent sends.
    #[test]
    fn the_captured_background_updates_read() {
        let (mut spawns, mut ends, mut tasks, mut progress, mut states) = (0, 0, 0, 0, 0);
        for (name, bytes) in [
            ("claude-subagent", &include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-subagent.log")[..]),
            ("claude-subagent-background", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-subagent-background.log")),
            ("claude-subagent-parallel", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-subagent-parallel.log")),
            ("claude-forked-skill", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-forked-skill.log")),
            ("claude-subagent-cancel", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-subagent-cancel.log")),
            ("claude-bg-bash", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-bg-bash.log")),
            ("claude-bg-stop", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-bg-stop.log")),
            ("codex-bg-terminal", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-bg-terminal.log")),
            ("codex-subagent", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-subagent-codex.log")),
        ] {
            let codex = name.starts_with("codex");
            for decoded in decode_capture(bytes).1 {
                let Ok(Decoded::Update(update)) = decoded else {
                    continue;
                };
                match update {
                    Update::SubagentSpawned(spawn) => {
                        // Claude relays the prompt; Codex sends none and
                        // a placeholder task (B11).
                        assert_eq!(spawn.prompt.is_some(), !codex, "{name}");
                        if codex {
                            assert_eq!((spawn.prompt, spawn.task.as_str()), (None, "Delegated task for List files"));
                        }
                        spawns += 1;
                    }
                    Update::SubagentState { end, .. } => {
                        assert!(matches!(end, ChildEnd::Completed | ChildEnd::Cancelled), "{name}: {end:?}");
                        ends += 1;
                    }
                    Update::TaskSpawned(task) => {
                        assert!(task.stoppable, "{name}");
                        if codex {
                            // Codex's id is the call's.
                            assert_eq!((task.kind, task.call.as_deref()), (TaskKind::Shell, Some(task.id.as_str())));
                        } else if task.kind == TaskKind::Turn {
                            assert!(task.id.starts_with("autonomous-turn-") && task.name == "Claude is working", "{name}");
                        }
                        tasks += 1;
                    }
                    Update::TaskProgress(form) => {
                        assert!(form.output.is_some_and(|path| path.ends_with(".output")), "{name}");
                        progress += 1;
                    }
                    Update::TaskState { state, .. } => {
                        assert!(matches!(state, TaskState::Completed | TaskState::Stopped), "{name}: {state:?}");
                        states += 1;
                    }
                    Update::Unreadable { kind } => panic!("{name}: {kind:?}"),
                    Update::UserChunk { .. }
                    | Update::AgentChunk { .. }
                    | Update::ThoughtChunk { .. }
                    | Update::Notice(_)
                    | Update::Cursor(_)
                    | Update::ToolCall(_)
                    | Update::ToolChanged(_)
                    | Update::SessionInfo(_)
                    | Update::Commands { .. }
                    | Update::Options(_)
                    | Update::Current { .. }
                    | Update::Usage(_)
                    | Update::Plan(_)
                    | Update::Compaction(_)
                    | Update::CompactionChunk { .. }
                    | Update::Suggested { .. }
                    | Update::Ignored { .. } => {}
                }
            }
        }
        assert!(spawns >= 6 && ends >= 6 && tasks >= 5 && progress >= 2 && states >= 5, "{spawns} {ends} {tasks} {progress} {states}");
    }

    /// Task 2.4: a stop's answer and a goal action's, as the captures
    /// answered them (B2, B9, B10, B12), and shapes that don't read.
    #[test]
    fn the_stop_and_goal_answers_read() {
        assert_eq!(stop_task_result(&json!({"stopped": true})), Ok(StopAnswer::Stopped));
        assert_eq!(stop_task_result(&json!({"stopped": false})), Ok(StopAnswer::NotStopped));
        for bad in [json!({}), json!({"stopped": "yes"}), json!(null), json!([true])] {
            assert!(stop_task_result(&bad).is_err(), "{bad}");
        }
        assert_eq!(goal_result(&json!({})), Ok(()));
        assert_eq!(goal_result(&json!(null)), Ok(()));
        assert!(goal_result(&json!("done")).is_err());
        let (mut stops, mut goals, mut refused) = (Vec::new(), 0, 0);
        for bytes in [
            &include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-bg-stop.log")[..],
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-bg-terminal.log"),
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-goal.log"),
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-goal-codex.log"),
        ] {
            for (method, _, answer) in answers(bytes) {
                match (method.as_str(), answer.get("result")) {
                    ("_session/async_task/stop", Some(result)) => stops.push(stop_task_result(result)),
                    ("_session/goal", Some(result)) => {
                        assert_eq!(goal_result(result), Ok(()));
                        goals += 1;
                    }
                    // Claude's refusal of `pause`, which it doesn't
                    // advertise.
                    ("_session/goal", None) => refused += 1,
                    _ => {}
                }
            }
        }
        // B2: the stop, then a repeat and an unknown id; B10: the stop.
        assert_eq!(
            stops,
            [Ok(StopAnswer::Stopped), Ok(StopAnswer::NotStopped), Ok(StopAnswer::NotStopped), Ok(StopAnswer::Stopped)]
        );
        assert_eq!((goals, refused), (4, 1));
    }

    /// Tasks 2.2 and 2.3: arbitrary fields under each of the five kinds
    /// always decode, to the kind's update or to unreadable, never to a
    /// bad line or a panic.
    #[test]
    fn arbitrary_background_updates_read_or_are_unreadable() {
        fn arbitrary(rng: &mut XorShift, depth: usize) -> Value {
            let words = ["", "c1", "completed", "stopped", "shell", "turn", "x\u{7}"];
            match rng.below(if depth == 0 { 4 } else { 6 }) {
                0 => Value::Null,
                1 => json!(rng.below(2) == 0),
                2 => json!(rng.below(1000)),
                3 => json!(words[rng.below(words.len())]),
                4 => Value::Array((0..rng.below(3)).map(|_| arbitrary(rng, depth - 1)).collect()),
                _ => Value::Object((0..rng.below(3)).map(|_| ("k".to_owned(), arbitrary(rng, depth - 1))).collect()),
            }
        }
        let kinds = [
            (BackgroundKind::SubagentSpawned, &["subagentSessionId", "name", "task", "prompt", "capabilities"][..]),
            (BackgroundKind::SubagentState, &["subagentSessionId", "state"]),
            (BackgroundKind::TaskSpawned, &["asyncTaskId", "name", "taskType", "description", "canStop", "outputFilePath", "toolCallId"]),
            (BackgroundKind::TaskProgress, &["asyncTaskId", "description", "summary", "outputFilePath", "toolCallId"]),
            (BackgroundKind::TaskState, &["asyncTaskId", "state", "summary"]),
        ];
        let mut rng = XorShift(0xbb67_ae85_84ca_a73b);
        let (mut read, mut unread) = (0, 0);
        for _ in 0..20_000 {
            let (kind, keys) = kinds[rng.below(kinds.len())];
            let mut update = Map::new();
            update.insert("sessionUpdate".into(), json!(kind.name()));
            for key in keys {
                if rng.below(5) != 0 {
                    // Mostly a string, the shape each field has.
                    let value = if rng.below(3) == 0 { arbitrary(&mut rng, 2) } else { json!(["c1", "completed", "shell", "running"][rng.below(4)]) };
                    update.insert((*key).into(), value);
                }
            }
            let decoded = background_update(Value::Object(update.clone()));
            let kind_of = match &decoded {
                Update::SubagentSpawned(form) => {
                    assert!(!form.child.is_empty());
                    BackgroundKind::SubagentSpawned
                }
                Update::SubagentState { child, .. } => {
                    assert!(!child.is_empty());
                    BackgroundKind::SubagentState
                }
                Update::TaskSpawned(form) => {
                    assert!(!form.id.is_empty() && form.call.as_deref() != Some(""));
                    BackgroundKind::TaskSpawned
                }
                Update::TaskProgress(form) => {
                    assert!(!form.id.is_empty());
                    BackgroundKind::TaskProgress
                }
                Update::TaskState { id, .. } => {
                    assert!(!id.is_empty());
                    BackgroundKind::TaskState
                }
                Update::Unreadable { kind } => {
                    unread += 1;
                    *kind
                }
                other => panic!("{update:?}: {other:?}"),
            };
            assert_eq!(kind_of, kind, "{update:?}");
            read += usize::from(!matches!(decoded, Update::Unreadable { .. }));
        }
        assert!(read > 1000 && unread > 1000, "{read} {unread}");
    }

    // --- the agent's login (OpenSpec change `agents-billing-plan`) --------

    /// The captured auth statuses, then the ones written by hand by name.
    const STATUS_CAPTURES: [&str; 4] = [
        include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.118.1-auth-status-old.json"),
        include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.118.1-auth-status.json"),
        include_str!("../../../tests/fixtures/acp/codex-acp-2.16.1-auth-status-old.json"),
        include_str!("../../../tests/fixtures/acp/codex-acp-2.16.1-auth-status.json"),
    ];
    const AUTH_RECONSTRUCTED: &str = include_str!("../../../tests/fixtures/acp/auth-status-reconstructed.json");

    /// What the fixtures put in place of each email, organization and name.
    const PLACEHOLDERS: [&str; 3] = ["user@example.invalid", "Example Org", "Example User"];

    fn auth_params(message: &str) -> Value {
        match decode(message.trim().as_bytes()) {
            Ok(Message::Notification { method, params }) => {
                assert_eq!(notification_kind(&method), NotificationKind::AuthStatus);
                params
            }
            other => panic!("not an auth status: {other:?}"),
        }
    }

    fn reconstructed() -> BTreeMap<String, Value> {
        let messages: BTreeMap<String, Value> = serde_json::from_str(AUTH_RECONSTRUCTED).unwrap();
        messages.into_iter().map(|(name, message)| (name, auth_params(&message.to_string()))).collect()
    }

    fn login(kind: AccountKind, plan: Option<&str>, label: Option<&str>) -> Option<Login> {
        Some(Login { kind, plan: plan.map(str::to_owned), label: label.map(str::to_owned) })
    }

    /// Spec "A subscription" and "The stable message", and Codex's pair,
    /// whose second names no kind.
    #[test]
    fn the_captured_auth_statuses_read_as_their_logins() {
        let [claude_old, claude, codex_old, codex] = STATUS_CAPTURES.map(|text| auth_status(&auth_params(text)));
        assert_eq!(claude_old, login(AccountKind::Subscription, Some("max"), Some("Claude Max")));
        assert_eq!(claude, claude_old);
        assert_eq!(codex_old, login(AccountKind::Subscription, Some("free"), Some("ChatGPT Free")));
        assert_eq!(codex, login(AccountKind::Unstated, None, Some("ChatGPT Free")));
    }

    #[test]
    fn each_kind_of_login_reads_alike_in_both_forms_and_the_active_account_is_the_one_used() {
        let read = reconstructed();
        let of = |name: &str| auth_status(&read[name]);
        for (name, kind, label) in [
            ("api_key", AccountKind::ApiKey, "Anthropic API key"),
            ("external", AccountKind::External, "AWS Bedrock"),
            ("gateway", AccountKind::Gateway, "Gateway"),
        ] {
            assert_eq!(of(name), login(kind, None, Some(label)), "{name}");
            assert_eq!(of(&format!("{name}_old")), of(name), "{name}");
        }
        assert_eq!(of("signed_out_old"), login(AccountKind::None, None, Some("Not signed in")));
        assert_eq!(of("signed_out"), login(AccountKind::None, None, None));
        assert_eq!(of("several"), login(AccountKind::ApiKey, None, Some("Anthropic API key")), "the active one");
        // None active: the first. No accounts: nothing said.
        let first = json!({"state": "authenticated", "accounts": [{"label": "A"}, {"label": "B"}]});
        assert_eq!(auth_status(&first), login(AccountKind::Unstated, None, Some("A")));
        for state in ["authenticated", "not_required", "unknown", "_later"] {
            assert_eq!(auth_status(&json!({"state": state})), Some(Login::default()), "{state}");
        }
        // A kind this build doesn't know is kept by its name.
        let device = json!({"authStatus": {"kind": "device", "label": "Device"}});
        assert_eq!(auth_status(&device), login(AccountKind::Other("device".into()), None, Some("Device")));
    }

    /// Spec "Unreadable": what isn't an auth status changes nothing, and a
    /// field of the wrong type beside the kind is left out alone.
    #[test]
    fn a_status_that_isnt_one_is_unreadable() {
        for params in [
            json!("busy"),
            json!(null),
            json!([]),
            json!({}),
            json!({"authStatus": "account"}),
            json!({"authStatus": {"kind": 7}}),
            json!({"state": 1}),
            json!({"accounts": []}),
            json!({"state": "authenticated", "accounts": {"label": "A"}}),
        ] {
            assert_eq!(auth_status(&params), None, "{params}");
        }
        let odd = json!({"authStatus": {"kind": "account", "label": 7, "account": "max"}});
        assert_eq!(auth_status(&odd), login(AccountKind::Subscription, None, None));
        let long = json!({"authStatus": {"kind": "account", "label": "é\u{1}".repeat(300)}});
        let label = auth_status(&long).and_then(|login| login.label).unwrap();
        assert!(label.len() <= crate::usage::MAX_TEXT && !label.chars().any(char::is_control), "{label:?}");
    }

    /// Spec "The server never keeps a login's email or organization": no
    /// placeholder's bytes are in any fixture's form, as encoded or as
    /// `Debug` prints it, wherever the message held them.
    #[test]
    fn a_login_never_holds_who_is_behind_the_account() {
        let mut all: Vec<Value> = STATUS_CAPTURES.iter().map(|text| auth_params(text)).collect();
        all.extend(reconstructed().into_values());
        // Deeper, under other cases, and in the texts that are kept.
        let (email, organization, name) = (PLACEHOLDERS[0], PLACEHOLDERS[1], PLACEHOLDERS[2]);
        all.extend([
            json!({"authStatus": {"kind": "account", "label": email, "account": {"plan": "max", "email": email}}}),
            json!({"authStatus": {"kind": "account", "label": format!("Claude Team ({organization})"), "account": {"plan": organization, "organization": {"id": 1, "title": organization}}}}),
            json!({"authStatus": {"kind": name, "label": name.to_uppercase(), "Name": name, "Email": email}}),
            json!({"authStatus": {"kind": "account", "label": email, "account": {"plan": "max"}}}),
            json!({"authStatus": {"kind": "account", "label": "user", "account": {"email": email}}}),
            json!({"state": "authenticated", "email": email, "accounts": [{"label": format!("{name} · Max"), "name": name, "_meta": {"claudeCode": {"kind": "account", "plan": "max", "account": {"email": email}}}}]}),
        ]);
        for params in &all {
            let login = auth_status(params).unwrap_or_else(|| panic!("unreadable: {params}"));
            let shown = format!("{} {login:?}", serde_json::to_string(&login).unwrap()).to_lowercase();
            for held in PLACEHOLDERS {
                assert!(!shown.contains(&held.to_lowercase()), "{held} in {shown}");
            }
        }
        // What goes is the text alone: the kind still says who pays.
        let named = auth_status(&all[all.len() - 6]);
        assert_eq!(named, login(AccountKind::Subscription, Some("max"), None));
        assert_eq!(auth_status(&all[all.len() - 2]), login(AccountKind::Subscription, None, None), "a login name");
    }

    /// Every email, organization and name in the auth fixtures is one of the
    /// placeholders, so a fixture made from a later capture can't bring a
    /// person's into the repository.
    #[test]
    fn the_auth_fixtures_name_no_one() {
        fn check(value: &Value, whose: Option<Whose>) {
            match value {
                Value::Object(object) => {
                    for (key, inner) in object {
                        check(inner, Whose::of(key, whose));
                    }
                }
                Value::Array(items) => items.iter().for_each(|item| check(item, whose)),
                Value::String(text) => {
                    assert!(PLACEHOLDERS.contains(&text.as_str()) || whose.is_none(), "an account's text isn't a placeholder");
                    assert!(PLACEHOLDERS.contains(&text.as_str()) || !text.contains('@'), "a text outside an account holds an address");
                }
                Value::Null | Value::Bool(_) | Value::Number(_) => {}
            }
        }
        for text in STATUS_CAPTURES.iter().chain([&AUTH_RECONSTRUCTED]) {
            check(&serde_json::from_str(text).unwrap(), None);
        }
    }

    /// The label kept for `label` of an account with `account`'s fields.
    fn label_beside(label: &str, account: Value) -> Option<String> {
        let params = json!({"authStatus": {"kind": "account", "label": label, "account": account}});
        let login = auth_status(&params).expect("readable");
        assert_eq!(login.kind, AccountKind::Subscription, "the kind still says who pays");
        login.label
    }

    /// Spec "A label that names the user in part": a login name or a word
    /// of the name inside a longer label, a value under a key like the
    /// account's, other spacing and punctuation, and a control character.
    #[test]
    fn a_label_that_holds_part_of_who_is_behind_the_account_is_dropped() {
        let jane = || json!({"email": "jdoe@example.invalid", "name": "Jane Doe", "organization": "Example Org"});
        for label in [
            "jdoe",
            "jdoe (Max)",
            "Claude Max · JDoe",
            "Jane's Claude Max",
            "Claude Max for doe",
            "JaneDoe Max",
            "Jane\u{1} Doe",
            "Ja\u{1}ne's Max",
            "Example-Org",
            "Claude Team, Example  Org",
            "exampleorg",
            "MyExampleOrgTeam",
            "Exa\u{7}mple Org",
            "jdoe @ example.invalid",
        ] {
            assert_eq!(label_beside(label, jane()), None, "{label:?}");
        }
        // A name past the bound isn't half kept.
        assert_eq!(label_beside(&format!("{} Example Org", "x".repeat(crate::usage::MAX_TEXT - 5)), jane()), None);
        for (key, value, label) in [
            ("emailAddress", json!("jdoe@example.invalid"), "jdoe (Max)"),
            ("userEmail", json!("jdoe+agents@example.invalid"), "jdoe (Max)"),
            ("organizationName", json!("Example Org"), "Example Org Max"),
            ("orgName", json!("Example Org"), "Example Org Max"),
            ("displayName", json!("Jane Doe"), "Jane (Max)"),
            ("user", json!("jdoe42"), "Max jdoe42"),
            ("USERNAME", json!(["jdoe"]), "Max jdoe"),
            ("user", json!({"id": 7, "handle": "jdoe"}), "Max jdoe"),
            ("org", json!({"title": "Acme"}), "Claude Team (Acme)"),
            // Too short to look for among a label's words, but not alone.
            ("email", json!("jd@example.invalid"), "JD"),
        ] {
            assert_eq!(label_beside(label, json!({key: value.clone()})), None, "{key}: {value}, {label:?}");
        }
    }

    /// A dotted login's own words are looked for too, where the account has
    /// no name to say them (Claude's status has an email and no `name`), and
    /// the ordinary labels stay beside another dotted login.
    #[test]
    fn a_dotted_login_names_its_own_words() {
        let dotted = json!({"email": "jane.doe+agents@example.invalid"});
        for label in ["Jane's Max", "Doe (Max)", "Max for jane.doe", "JaneDoe Plus", "Jane\u{1} Max"] {
            assert_eq!(label_beside(label, dotted.clone()), None, "{label:?}");
        }
        for account in [json!({"email": "ro.lund@example.invalid"}), json!({"email": "kit.park+claude@example.invalid"})] {
            for label in ["Claude Max", "Claude Pro", "Claude Team", "ChatGPT Plus", "ChatGPT Free"] {
                assert_eq!(label_beside(label, account.clone()).as_deref(), Some(label), "{account}");
            }
        }
    }

    /// A key that says plan, type or kind holds the login's own words, not
    /// the account's, wherever it sits (`planName`, `organizationType`,
    /// `user.type`), so a label that repeats one is kept.
    #[test]
    fn a_plan_or_type_under_an_account_key_is_the_logins_own() {
        for account in [
            json!({"planName": "Claude Max", "email": "jdoe@example.invalid"}),
            json!({"organizationType": "claude_max", "name": "Jane Doe"}),
            json!({"user": {"type": "max", "displayName": "Jane Doe"}}),
            json!({"organization": {"kind": "Claude Max", "title": "Example Org"}}),
        ] {
            assert_eq!(label_beside("Claude Max", account.clone()).as_deref(), Some("Claude Max"), "{account}");
        }
        // The names beside them are still the account's.
        assert_eq!(label_beside("Jane Max", json!({"planName": "max", "user": {"type": "max", "displayName": "Jane Doe"}})), None);
    }

    /// The ordinary labels stay for an account whose words they don't hold,
    /// even when its letters are among theirs.
    #[test]
    fn an_ordinary_label_stays_beside_an_unrelated_account() {
        let accounts = [
            json!({"email": "jdoe@example.invalid", "name": "Jane Doe", "organization": "Example Org"}),
            // Parts of the labels' words, or across two of them.
            json!({"email": "laud@example.invalid", "name": "Ma Dema", "organization": "Laud"}),
            json!({"email": "ro@example.invalid", "name": "Al P", "organization": "Ax"}),
            // An organization's words alone say little, nor does a tag.
            json!({"email": "jdoe+claude@example.invalid", "organization": "Example Max Team", "orgName": "Free Pro API"}),
            json!({"user": {"plan": "max", "kind": "Claude", "displayName": "Jane Doe"}}),
            json!({"email": "", "name": " ", "organization": "--", "username": null}),
            json!({}),
        ];
        for account in accounts {
            for label in ["Claude Max", "Claude Pro", "Claude Team", "ChatGPT Free", "Anthropic API key", "AWS Bedrock", "Gateway"] {
                assert_eq!(label_beside(label, account.clone()).as_deref(), Some(label), "{account}");
            }
        }
        let stable = json!({"state": "authenticated", "accounts": [{"label": "Claude Max", "active": true, "displayName": "Jane Doe",
            "emailAddress": "jdoe@example.invalid", "_meta": {"claudeCode": {"kind": "account", "plan": "max"}}}]});
        assert_eq!(auth_status(&stable), login(AccountKind::Subscription, Some("max"), Some("Claude Max")));
    }

    /// Mutated auth statuses never panic the decoder, and none ever gives a
    /// text past its bound or an address.
    #[test]
    fn mutated_auth_statuses_never_panic_or_keep_an_address() {
        let mut rng = XorShift(0x3c6e_f372_fe94_f82b);
        let seeds: Vec<&str> = STATUS_CAPTURES.iter().copied().chain([AUTH_RECONSTRUCTED]).collect();
        let alphabet = br#"{}[]":,@.0123456789 nulltruefalse_authStatuskindlabelaccounts"#;
        let mut read = 0;
        for round in 0..4000 {
            let mut bytes = seeds[round % seeds.len()].as_bytes().to_vec();
            for _ in 0..=rng.below(6) {
                let at = rng.below(bytes.len().max(1));
                match rng.below(3) {
                    0 if at < bytes.len() => {
                        bytes.remove(at);
                    }
                    1 if at < bytes.len() => bytes[at] = alphabet[rng.below(alphabet.len())],
                    _ => bytes.insert(at, alphabet[rng.below(alphabet.len())]),
                }
            }
            let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
                continue;
            };
            let messages: Vec<&Value> = match value.get("params") {
                Some(params) => vec![params],
                None => value.as_object().into_iter().flat_map(|object| object.values()).filter_map(|message| message.get("params")).collect(),
            };
            for params in messages {
                if let Some(login) = auth_status(params) {
                    read += 1;
                    let texts = [login.label.as_deref(), login.plan.as_deref(), Some(login.kind.as_str())];
                    for text in texts.into_iter().flatten() {
                        assert!(text.len() <= crate::usage::MAX_TEXT, "{text}");
                        assert!(!Account::default().names(text), "{text}");
                    }
                }
            }
        }
        assert!(read > 1000, "{read}");
    }

    // --- the agents' quota (OpenSpec change `agents-quota-status`) -------

    const CLAUDE_PUSH: &str = include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.118.1-quota-push.json");
    const CLAUDE_ANSWER: &str = include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.118.1-quota-answer.json");
    const CODEX_ANSWER: &str = include_str!("../../../tests/fixtures/acp/codex-acp-2.16.1-quota-answer.json");
    const CLAUDE_INITIALIZE: &str =
        include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.118.1-quota-initialize.json");
    const QUOTA_EXCEEDED_ANSWER: &str = include_str!("../../../tests/fixtures/acp/quota-exceeded-synthetic.json");
    const CLAUDE_EMPTY_ANSWER: &str =
        include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.118.1-quota-answer-empty.json");
    const CLAUDE_DECIMAL_PUSH: &str =
        include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.118.1-quota-push-decimal-reconstructed.json");

    /// Every quota fixture, the fuzz test's seeds.
    const QUOTA_FIXTURES: [&str; 7] = [
        CLAUDE_PUSH,
        CLAUDE_ANSWER,
        CODEX_ANSWER,
        CLAUDE_INITIALIZE,
        QUOTA_EXCEEDED_ANSWER,
        CLAUDE_EMPTY_ANSWER,
        CLAUDE_DECIMAL_PUSH,
    ];

    fn read(params: &Value) -> QuotaSnapshot {
        match quota_snapshot(params, 1_797_570_000) {
            QuotaRead::Read(snapshot) => snapshot,
            QuotaRead::Unreadable => panic!("unreadable: {params}"),
        }
    }

    #[test]
    fn claudes_push_and_answer_read_as_its_three_pools() {
        let Ok(Message::Notification { method, params }) = decode(CLAUDE_PUSH.trim().as_bytes()) else {
            panic!("the push decodes");
        };
        assert_eq!(notification_kind(&method), NotificationKind::Quota);
        let pushed = read(&params);
        let Ok(Message::Response { result, .. }) = decode(CLAUDE_ANSWER.trim().as_bytes()) else {
            panic!("the answer decodes");
        };
        assert_eq!(read(&result), pushed, "a push and an answer carry the same snapshot");
        assert_eq!(pushed.source, QuotaSource::Acp);
        assert_eq!(pushed.observed_at, 1_797_570_000);
        assert_eq!(pushed.omitted, 0);
        let ids: Vec<&str> = pushed.pools.iter().map(|pool| pool.id.as_str()).collect();
        assert_eq!(ids, ["plan", "seven_day_fable", "extra_usage"]);
        let plan = pushed.pool("plan").unwrap();
        assert_eq!(plan.label.as_deref(), Some("Plan usage"));
        assert_eq!(plan.url.as_deref(), Some("https://claude.ai/settings/usage"));
        assert_eq!(plan.state, PoolState::Available);
        let five = &plan.meters[0];
        assert_eq!((five.id.as_str(), five.label.as_deref()), ("five_hour", Some("5-hour limit")));
        assert_eq!(five.window, WindowLength::Minutes(300));
        assert_eq!(five.share, Some(Share::from_tenths(109)));
        assert_eq!(five.resets_at, Some(1_797_577_800));
        assert_eq!(five.status, MeterStatus::Ok);
        assert_eq!(plan.meters[1].window, WindowLength::Minutes(7 * 24 * 60));
        let fable = pushed.pool("seven_day_fable").unwrap();
        assert_eq!((fable.meters[0].share, fable.meters[0].status.clone()), (Some(Share::from_tenths(0)), MeterStatus::Unstated));
        let extra = pushed.pool("extra_usage").unwrap();
        assert_eq!(extra.state, PoolState::Unavailable);
        assert_eq!(extra.description.as_deref(), Some("Disabled by your organization"));
        assert!(extra.meters.is_empty());
    }

    /// Claude's push during a turn under `haiku` (the Windows session's
    /// probe, 2026-12-19): the Fable pool's share has decimals, and the
    /// pool for another model than the current one is kept as sent; an
    /// answer with no pools reads as a snapshot of none, which the
    /// connection takes as "nothing yet" (`share.rs`).
    #[test]
    fn claudes_push_with_decimal_shares_keeps_every_pool_and_an_empty_answer_reads_empty() {
        let Ok(Message::Notification { params, .. }) = decode(CLAUDE_DECIMAL_PUSH.trim().as_bytes()) else {
            panic!("the push decodes");
        };
        let pushed = read(&params);
        assert_eq!(pushed.omitted, 0);
        let ids: Vec<&str> = pushed.pools.iter().map(|pool| pool.id.as_str()).collect();
        assert_eq!(ids, ["plan", "seven_day_fable", "extra_usage"]);
        let shares = |pool: &str| -> Vec<Option<Share>> {
            pushed.pool(pool).map(|pool| pool.meters.iter().map(|meter| meter.share).collect()).unwrap_or_default()
        };
        assert_eq!(shares("plan"), [Some(Share::from_tenths(112)), Some(Share::from_tenths(16))]);
        assert_eq!(shares("seven_day_fable"), [Some(Share::from_tenths(27))]);
        let Ok(Message::Response { result, .. }) = decode(CLAUDE_EMPTY_ANSWER.trim().as_bytes()) else {
            panic!("the answer decodes");
        };
        let empty = read(&result);
        assert!(empty.pools.is_empty() && empty.omitted == 0, "{empty:?}");
    }

    #[test]
    fn codexs_answer_reads_as_its_window_and_exhausted_credits() {
        let Ok(Message::Response { result, .. }) = decode(CODEX_ANSWER.trim().as_bytes()) else {
            panic!("the answer decodes");
        };
        let snapshot = read(&result);
        let codex = snapshot.pool("codex").unwrap();
        assert_eq!(codex.label, None);
        let primary = &codex.meters[0];
        assert_eq!(primary.window, WindowLength::Minutes(30 * 24 * 60));
        assert_eq!(primary.share, Some(Share::from_tenths(170)));
        assert_eq!(primary.resets_at, Some(1_798_167_105));
        let credits = snapshot.pool("credits").unwrap();
        assert_eq!((credits.state.clone(), credits.meters.len()), (PoolState::Exhausted, 0));
    }

    #[test]
    fn initialize_reads_quota_offered_only_as_an_object() {
        let Ok(Message::Response { result, .. }) = decode(CLAUDE_INITIALIZE.trim().as_bytes()) else {
            panic!("the answer decodes");
        };
        assert!(initialize_result(result.clone()).unwrap().quota);
        let mut not = result.clone();
        not["agentCapabilities"]["quota"] = json!(true);
        assert!(!initialize_result(not).unwrap().quota, "`true` isn't the capability");
        let mut absent = result;
        absent["agentCapabilities"].as_object_mut().unwrap().remove("quota");
        assert!(!initialize_result(absent).unwrap().quota);
    }

    #[test]
    fn a_quota_exceeded_answer_names_its_limit_and_bad_data_names_none() {
        let Ok(Message::Error { error, .. }) = decode(QUOTA_EXCEEDED_ANSWER.trim().as_bytes()) else {
            panic!("the answer decodes");
        };
        assert_eq!(
            failure(&error),
            Failure::QuotaExceeded {
                pool: Some("plan".into()),
                meter: Some("five_hour".into()),
                resets_at: Some(1_797_577_800),
            }
        );
        for data in [None, Some(json!("busy")), Some(json!({"poolId": 7, "meterId": "", "resetsAt": "soon"}))] {
            let error = RpcError { code: QUOTA_EXCEEDED, message: "Usage limit reached".into(), data };
            assert_eq!(failure(&error), Failure::QuotaExceeded { pool: None, meter: None, resets_at: None });
        }
    }

    /// Ids are cleaned alike in a snapshot and a refusal (review L3): a
    /// refusal still names the pool and meter the snapshot holds, and no
    /// control character is kept.
    #[test]
    fn a_snapshots_ids_and_a_refusals_are_cleaned_alike() {
        let (pool, meter) = ("pl\u{1b}[31man", "five\u{7}_hour");
        let snapshot = read(&json!({"pools": [{"poolId": pool, "meters": [{"meterId": meter, "usedPercent": 100}]}]}));
        let error = RpcError {
            code: QUOTA_EXCEEDED,
            message: "Usage limit reached".into(),
            data: Some(json!({"poolId": pool, "meterId": meter})),
        };
        let Failure::QuotaExceeded { pool: Some(refused_pool), meter: Some(refused_meter), .. } = failure(&error) else {
            panic!("names its limit");
        };
        assert_eq!(snapshot.pools[0].id, refused_pool);
        assert_eq!(snapshot.pools[0].meters[0].id, refused_meter);
        assert!(!refused_pool.chars().chain(refused_meter.chars()).any(char::is_control), "{refused_pool:?} {refused_meter:?}");
    }

    #[test]
    fn a_bad_meter_is_left_out_and_counted_and_bad_params_are_unreadable() {
        let params = json!({"pools": [{"poolId": "plan", "meters": [
            {"meterId": "five_hour", "usedPercent": "high"},
            {"meterId": "seven_day", "usedPercent": 1.4},
        ]}]});
        let snapshot = read(&params);
        let ids: Vec<&str> = snapshot.pools[0].meters.iter().map(|meter| meter.id.as_str()).collect();
        assert_eq!((ids, snapshot.omitted), (vec!["seven_day"], 1));
        for params in [json!("busy"), json!(null), json!({}), json!({"pools": "plan"})] {
            assert_eq!(quota_snapshot(&params, 0), QuotaRead::Unreadable, "{params}");
        }
    }

    #[test]
    fn pools_past_the_bound_are_cut_and_counted_and_unknown_keys_kept() {
        let pools: Vec<Value> = (0..20).map(|n| json!({"poolId": format!("p{n}"), "meters": [], "_meta": {"n": n}})).collect();
        let snapshot = read(&json!({"pools": pools, "_meta": {"x": 1}, "later": true}));
        assert_eq!((snapshot.pools.len(), snapshot.omitted), (MAX_QUOTA_POOLS, 4));
        assert_eq!(snapshot.pools[15].id, "p15");
        assert_eq!(snapshot.pools[3].extra.get("_meta"), Some(&json!({"n": 3})));
        assert_eq!(snapshot.extra.get("_meta"), Some(&json!({"x": 1})));
        assert_eq!(snapshot.extra.get("later"), Some(&json!(true)));
        // `null` is absent.
        let nulls = read(&json!({"pools": [{"poolId": "p", "label": null, "state": null, "meters": [
            {"meterId": "m", "usedPercent": null, "window": null}
        ]}]}));
        assert_eq!((nulls.omitted, nulls.pools[0].label.clone(), nulls.pools[0].meters[0].share), (0, None, None));
    }

    #[test]
    fn amounts_with_a_unit_give_a_share_and_without_one_stay_as_sent() {
        let snapshot = read(&json!({"pools": [{"poolId": "extra_usage", "meters": [
            {"meterId": "spend", "used": 12.4, "limit": 50, "unit": "USD", "window": "P1M", "status": "warning"},
            {"meterId": "loose", "used": 3, "limit": 4},
        ]}]}));
        let spend = &snapshot.pools[0].meters[0];
        let amounts = spend.amounts.as_ref().unwrap();
        assert_eq!(amounts.used_nano, Some(Nano::new(12_400_000_000)));
        assert_eq!(amounts.limit_nano, Some(Nano::new(50_000_000_000)));
        assert_eq!(amounts.unit, Unit::Currency("USD".into()));
        assert_eq!(spend.share, Some(Share::from_tenths(248)));
        assert_eq!((spend.window.clone(), spend.status.clone()), (WindowLength::Months(1), MeterStatus::Warning));
        let loose = &snapshot.pools[0].meters[1];
        assert_eq!((loose.amounts.clone(), loose.extra.get("used")), (None, Some(&json!(3))));
    }

    #[test]
    fn a_snapshot_past_its_size_keeps_its_first_parts_and_counts_the_rest() {
        let text = "x".repeat(MAX_QUOTA_TEXT);
        let meters: Vec<Value> = (0..MAX_QUOTA_METERS).map(|n| json!({"meterId": format!("m{n}"), "label": text, "x": text})).collect();
        let pools: Vec<Value> = (0..MAX_QUOTA_POOLS).map(|n| json!({"poolId": format!("p{n}"), "meters": meters})).collect();
        let snapshot = read(&json!({"pools": pools}));
        let len = serde_json::to_vec(&snapshot).unwrap().len();
        assert!(len <= MAX_QUOTA, "{len}");
        assert_eq!(snapshot.pools[0].meters.len(), MAX_QUOTA_METERS, "the first pool whole");
        // A pool left out counts once; the meters cut from a kept pool
        // each count.
        let cut_pools = MAX_QUOTA_POOLS - snapshot.pools.len();
        let cut_meters: usize = snapshot.pools.iter().map(|pool| MAX_QUOTA_METERS - pool.meters.len()).sum();
        assert!(cut_pools > 0);
        assert_eq!(snapshot.omitted as usize, cut_pools + cut_meters);
        // Leaving out the last parts kept it within, and no more: the next
        // meter would not have fit.
        assert!(len + 2 * MAX_QUOTA_TEXT + 64 > MAX_QUOTA - QUOTA_RESERVE, "{len}");
    }
}
