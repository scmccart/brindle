//! The ACP version a session speaks (design decision 2 of
//! `agents-tool-content`, `ports R14`): [`Dialect`] is chosen once, from
//! `initialize`'s answer, kept by the session and its checkpoint, and is the
//! only place its variants are matched. Each method is one exhaustive
//! `match self` calling the same-named item of that version's module, as a
//! platform's module set exports the same names (`ports R5`), so a new
//! version fails to compile until every method has its arm.

use brindle_remote_protocol::serde_json::Value;
use brindle_transcript::Login;

use super::envelope::{BadParams, Id, RpcError};
use super::forms::{
    Answered, Continued, Elicitation, Failure, Initialized, InputCommand, Listing, Methods, NewSession, NotificationKind, Offered, OfferedOption, OptionKey, OwnTool,
    PermissionRequest, QuotaRead, Request, RequestKind, SessionUpdate, Steered, StopAnswer, TerminalMethod, TerminalRequest,
    ToldOfCalls,
};
use super::v1;

/// An ACP protocol version Brindle speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    V1,
}

/// A protocol version Brindle doesn't speak: the agent's answer named it,
/// or a checkpoint recorded it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unsupported {
    pub version: u64,
}

/// The `protocolVersion` an `initialize` answer names, read from the raw
/// result, since it is a number in every version; `None` when it is
/// missing or not a whole number.
pub fn spoken(result: &Value) -> Option<u64> {
    result.get("protocolVersion").and_then(Value::as_u64)
}

impl Dialect {
    /// The version `initialize` asks for.
    pub fn newest() -> Self {
        Self::V1
    }

    /// The dialect for protocol version `version`.
    pub fn from_version(version: u64) -> Result<Self, Unsupported> {
        match version {
            1 => Ok(Self::V1),
            _ => Err(Unsupported { version }),
        }
    }

    /// The protocol version this dialect speaks, as `initialize` and the
    /// checkpoint name it.
    pub fn version(self) -> u16 {
        match self {
            Self::V1 => v1::encode::VERSION,
        }
    }

    pub fn request_kind(self, method: &str) -> RequestKind {
        match self {
            Self::V1 => v1::decode::request_kind(method),
        }
    }

    pub fn notification_kind(self, method: &str) -> NotificationKind {
        match self {
            Self::V1 => v1::decode::notification_kind(method),
        }
    }

    /// The ACP session a message's params name, which a shared agent
    /// process's line is routed by (OpenSpec change `agents-shared-process`,
    /// decision 4).
    pub fn session_of(self, params: &Value) -> Option<String> {
        match self {
            Self::V1 => v1::decode::session_of(params),
        }
    }

    /// Whether a request of `method` is a prompt (decision 12).
    pub fn is_prompt(self, method: &str) -> bool {
        match self {
            Self::V1 => v1::decode::is_prompt(method),
        }
    }

    // The decoders that reach `serde_json::from_value` take their value by
    // value, so it moves into the schema crate's types (OpenSpec change
    // `agents-checkpoint-deltas`, decision 12); those that read by hand
    // borrow it.

    pub fn initialize_result(self, result: Value) -> Result<Initialized, BadParams> {
        match self {
            Self::V1 => v1::decode::initialize_result(result),
        }
    }

    pub fn auth_methods(self, result: &Value, terminal_advertised: bool) -> Methods {
        match self {
            Self::V1 => v1::decode::auth_methods(result, terminal_advertised),
        }
    }

    /// What the agent's error answer means, by this version's codes.
    pub fn failure(self, error: &RpcError) -> Failure {
        match self {
            Self::V1 => v1::decode::failure(error),
        }
    }

    pub fn new_session_result(self, result: Value) -> Result<NewSession, BadParams> {
        match self {
            Self::V1 => v1::decode::new_session_result(result),
        }
    }

    /// A continue's answer: the options it offers (OpenSpec change
    /// `agents-commands`, decision 12).
    pub fn continued_result(self, how: Continued, result: Value) -> Result<Offered, BadParams> {
        match self {
            Self::V1 => v1::decode::continued_result(how, result),
        }
    }

    /// The answer to a set of the option `key` names: the whole list when
    /// the answer carries one, `None` when it is empty by design.
    pub fn set_option_result(
        self,
        key: &OptionKey,
        result: &Value,
    ) -> Result<Option<Offered>, BadParams> {
        match self {
            Self::V1 => v1::decode::set_option_result(key, result),
        }
    }

    /// The answer to a rename of the conversation: the title the agent
    /// stored, when the answer gives one (OpenSpec change
    /// `agents-session-info`, decision 8).
    pub fn set_title_result(self, result: &Value) -> Result<Option<String>, BadParams> {
        match self {
            Self::V1 => v1::decode::set_title_result(result),
        }
    }

    /// The options after a list from `config_option_update` or a set's
    /// answer replaces `held`'s: the version's own options outside the
    /// config options (v1's modes and model list) stay until the new list
    /// covers them.
    pub fn merge_options(self, held: &[OfferedOption], update: Offered) -> Offered {
        match self {
            Self::V1 => v1::decode::merge_options(held, update),
        }
    }

    /// The method that continues a conversation as `how` says, for a
    /// failure's text.
    pub fn continue_method(self, how: Continued) -> &'static str {
        match self {
            Self::V1 => v1::encode::continue_method(how),
        }
    }

    /// A fork's answer: the new conversation's id (OpenSpec change
    /// `agents-air-session-management`, decision 5).
    pub fn fork_result(self, result: &Value) -> Result<String, BadParams> {
        match self {
            Self::V1 => v1::decode::fork_result(result),
        }
    }

    /// A background task stop's answer (OpenSpec change
    /// `agents-air-background-work`, decision 8).
    pub fn stop_task_result(self, result: &Value) -> Result<StopAnswer, BadParams> {
        match self {
            Self::V1 => v1::decode::stop_task_result(result),
        }
    }

    /// The answer to a message given to the running turn (OpenSpec change
    /// `agents-prompt-ghost-text-send-now`, decision 4); an outcome Brindle
    /// doesn't know doesn't read.
    pub fn steering_result(self, result: &Value) -> Result<Steered, BadParams> {
        match self {
            Self::V1 => v1::decode::steering_result(result),
        }
    }

    /// A goal action's answer (decision 12).
    pub fn goal_result(self, result: &Value) -> Result<(), BadParams> {
        match self {
            Self::V1 => v1::decode::goal_result(result),
        }
    }

    pub fn list_result(self, result: &Value) -> Result<Listing, BadParams> {
        match self {
            Self::V1 => v1::decode::list_result(result),
        }
    }

    /// A prompt's answer: its stop reason and the failure record it carries
    /// (OpenSpec change `agents-air-extensions`, decision 7).
    pub fn prompt_result(self, result: &Value) -> Result<Answered, BadParams> {
        match self {
            Self::V1 => v1::decode::prompt_result(result),
        }
    }

    pub fn session_update(self, params: Value) -> Result<SessionUpdate, BadParams> {
        match self {
            Self::V1 => v1::decode::session_update(params),
        }
    }

    pub fn permission_request(self, params: Value) -> Result<PermissionRequest, BadParams> {
        match self {
            Self::V1 => v1::decode::permission_request(params),
        }
    }

    /// Whether a notification's `params` tell of a tool call, or change one
    /// (OpenSpec change `agents-permission-rules`, decision 5).
    pub fn tells_of_a_call(self, params: &Value) -> bool {
        match self {
            Self::V1 => v1::decode::tells_of_a_call(params),
        }
    }

    /// What a session update's `params` say of tool calls, read or not.
    pub fn told_of_calls(self, params: &Value) -> ToldOfCalls {
        match self {
            Self::V1 => v1::decode::told_of_calls(params),
        }
    }

    /// Whether a line that isn't a message has something of one: it was cut, run
    /// together with other text, or a batch.
    pub fn may_be_a_message(self, line: &[u8]) -> bool {
        match self {
            Self::V1 => v1::decode::may_be_a_message(line),
        }
    }

    /// The agents' own tool of this name, if it is known.
    pub fn own_tool(self, name: &str) -> Option<OwnTool> {
        match self {
            Self::V1 => v1::known::tool(name),
        }
    }

    /// The ids of the tool calls that a message Brindle doesn't read names, if
    /// it names any.
    pub fn calls_named(self, params: &Value) -> Option<Vec<String>> {
        match self {
            Self::V1 => v1::decode::calls_named(params),
        }
    }

    /// What a tool entry's raw input says it runs, read from the text the
    /// log keeps of it (OpenSpec change `agents-permission-command`,
    /// decision 1).
    pub fn command_in(self, input: &str) -> InputCommand {
        match self {
            Self::V1 => v1::decode::command_in(input),
        }
    }

    /// A terminal request's params (OpenSpec change
    /// `agents-client-terminals`).
    pub fn terminal_request(
        self,
        method: TerminalMethod,
        params: Value,
    ) -> Result<TerminalRequest, BadParams> {
        match self {
            Self::V1 => v1::decode::terminal_request(method, params),
        }
    }

    /// An `elicitation/create` request's params (OpenSpec change
    /// `agents-form-elicitation`, decision 2).
    pub fn elicitation(self, params: Value) -> Result<Elicitation, BadParams> {
        match self {
            Self::V1 => v1::decode::elicitation(params),
        }
    }

    /// The line that asks the agent for its account's limits under `id`
    /// (OpenSpec change `agents-quota-status`, decision 2).
    pub fn quota_status_request(self, id: u64) -> Vec<u8> {
        match self {
            Self::V1 => v1::encode::encode(Request::QuotaStatus { id }),
        }
    }

    /// A quota snapshot the agent sent (a push's params or a request's
    /// result), read at `observed_at` (epoch seconds).
    pub fn quota_snapshot(self, params: &Value, observed_at: u64) -> QuotaRead {
        match self {
            Self::V1 => v1::decode::quota_snapshot(params, observed_at),
        }
    }

    /// The login an auth status names, its kind, plan and label alone, or
    /// `None` when it doesn't read (OpenSpec change `agents-billing-plan`,
    /// decision 1).
    pub fn auth_status(self, params: &Value) -> Option<Login> {
        match self {
            Self::V1 => v1::decode::auth_status(params),
        }
    }

    pub fn cancel_request(self, params: &Value) -> Result<Id, BadParams> {
        match self {
            Self::V1 => v1::decode::cancel_request(params),
        }
    }

    /// The line that writes `request`.
    pub fn encode(self, request: Request<'_>) -> Vec<u8> {
        match self {
            Self::V1 => v1::encode::encode(request),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use brindle_remote_protocol::serde_json::json;

    #[test]
    fn only_version_1_is_spoken() {
        assert_eq!(Dialect::from_version(1), Ok(Dialect::V1));
        for version in [0, 2, 65535, u64::MAX] {
            assert_eq!(Dialect::from_version(version), Err(Unsupported { version }));
        }
        assert_eq!(Dialect::newest(), Dialect::V1);
        assert_eq!(Dialect::newest().version(), 1);
    }

    #[test]
    fn the_spoken_version_is_a_whole_number_or_none() {
        assert_eq!(spoken(&json!({"protocolVersion": 2})), Some(2));
        assert_eq!(spoken(&json!({"protocolVersion": 70000})), Some(70000));
        assert_eq!(spoken(&json!({"protocolVersion": "1"})), None);
        assert_eq!(spoken(&json!({"protocolVersion": -1})), None);
        assert_eq!(spoken(&json!({})), None);
        assert_eq!(spoken(&json!(null)), None);
    }
}
