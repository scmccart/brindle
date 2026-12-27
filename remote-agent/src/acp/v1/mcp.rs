//! Which MCP tool a call is of, and what it asks for, as each agent that a
//! capture pins says it (OpenSpec change `agents-mcp-server`, design
//! decision 8): never from a title or a kind, which the model may word.
//!
//! | Agent | Server and tool | Input |
//! | --- | --- | --- |
//! | Claude | `_meta.claudeCode.toolName` (`mcp__SERVER__TOOL`) and AIR's `mcp` record; `name` beside them says the same | `rawInput` |
//! | Codex | `rawInput.server` and `.tool`, with `_meta.is_mcp_tool_call` | `rawInput.arguments` |
//! | Antigravity | `rawInput.ServerName` and `.ToolName` | `rawInput.Arguments` |
//!
//! - **Copilot has no row:** 1.0.129 was given the server and never called
//!   it, so nothing is known of how it would.
//! - **Antigravity's row is known by its keys alone:** the capture masked
//!   their values, and `Arguments` whole. So its input is read as an object,
//!   and in any other form it isn't read.
//! - **Which row counts is the reducer's to say**, by the agent's name: one
//!   agent's structure is another's tool arguments, which the model words.
//! - A key given twice can't be seen here, since a parsed object holds one:
//!   `envelope::repeats_a_key` sees it in the line.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use brindle_remote_protocol::serde_json::{Map, Value};
use brindle_remote_protocol::tools::{MAX_SEND_FILES, MAX_SEND_PATH};

use crate::acp::air::{self, AirRecord};
use crate::acp::forms::{McpCall, McpSaid, McpWays, OwnTool, Said, SendForm};

use super::known;

/// What `call` (a tool call, its update, or a permission request's
/// `toolCall`) says, read each agent's way.
pub fn ways(call: &Value) -> McpWays {
    let input = given(call, "rawInput");
    McpWays {
        claude: McpSaid { call: claude(call), input: input.map_or(Said::Nothing, send) },
        codex: input.map_or_else(McpSaid::default, |input| codex(call, input)),
        antigravity: input.map_or_else(McpSaid::default, |input| antigravity(call, input)),
        marked: marked(call),
        split_in_doubt: split_in_doubt(call),
    }
}

/// Whether `call` has something of an MCP call in a field that one of the
/// agents says it in ([`McpWays::marked`]).
fn marked(call: &Value) -> bool {
    call.as_object().is_some_and(marked_in)
}

fn marked_in(call: &Map<String, Value>) -> bool {
    let starts = |name: Option<&Value>| name.and_then(Value::as_str).is_some_and(|name| name.starts_with("mcp__"));
    let (meta, input) = (call.get("_meta"), call.get("rawInput"));
    let has = |of: Option<&Value>, pointer: &str| of.and_then(|of| of.pointer(pointer)).is_some_and(|value| !value.is_null());
    let claudes = starts(meta.and_then(|meta| meta.pointer("/claudeCode/toolName"))) || starts(call.get("name"));
    let records = has(meta, "/is_mcp_tool_call") || has(meta, "/jetbrains/air/mcp");
    let inputs = (has(input, "/server") && has(input, "/tool")) || has(input, "/ServerName") || has(input, "/ToolName");
    claudes || records || inputs
}

/// Whether [`joined`]'s split of Claude's name is a guess
/// ([`McpWays::split_in_doubt`]): a server's name may have a `__` of its own,
/// and AIR's record beside it says which it is.
fn split_in_doubt(call: &Value) -> bool {
    if call.pointer("/_meta/jetbrains/air/mcp").is_some_and(|record| !record.is_null()) {
        return false;
    }
    let names = [call.pointer("/_meta/claudeCode/toolName"), call.get("name")];
    names.into_iter().flatten().map(joined).any(|name| match name {
        Said::Is(McpCall { server, tool }) => server.is_empty() || tool.is_empty() || tool.contains("__") || server.ends_with('_') || tool.starts_with('_'),
        Said::Nothing | Said::Unreadable => false,
    })
}

/// Whether a permission request has no field that isn't known, and none that
/// was dropped as it was read (OpenSpec change `agents-permission-rules`,
/// decision 5).
pub fn whole(params: &Value) -> bool {
    let Some(request) = params.as_object() else {
        return false;
    };
    let Some(call) = request.get("toolCall").and_then(Value::as_object) else {
        return false;
    };
    only(request, &["sessionId", "toolCall", "options", "_meta"])
        && known::request_meta(request.get("_meta"))
        && call_whole(call)
        && options_read(request.get("options"))
}

/// The same of a call, of its update, and of a request's `toolCall`: every field
/// is one that a capture pins ([`known`]), and says one thing.
pub fn call_whole(call: &Map<String, Value>) -> bool {
    // The crate drops a kind and a status that it doesn't know.
    let kinds = ["read", "edit", "delete", "move", "search", "execute", "think", "fetch", "switch_mode", "other"];
    let statuses = ["pending", "in_progress", "completed", "failed"];
    let one_of = |key: &str, names: &[&str]| given_in(call, key).is_none_or(|name| name.as_str().is_some_and(|name| names.contains(&name)));
    known::call(call)
        && one_of("kind", &kinds)
        && one_of("status", &statuses)
        && own_tool(call).is_ok()
        // Antigravity says its input twice.
        && given_in(call, "args").is_none_or(|args| call.get("rawInput") == Some(args))
}

/// The line names a tool that nobody knows, or two.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolInDoubt;

/// The agent's own tool that `call` names, if it names one. An MCP tool's name
/// is [`ways`]' to read, and no own tool's.
pub fn own_tool(call: &Map<String, Value>) -> Result<Option<OwnTool>, ToolInDoubt> {
    let code = call.get("_meta").and_then(|meta| meta.pointer("/claudeCode/toolName"));
    let mut tools = [call.get("name"), code].into_iter().flatten().filter_map(Value::as_str).map(known::tool);
    if marked_in(call) {
        return if tools.all(|tool| tool.is_none()) { Ok(None) } else { Err(ToolInDoubt) };
    }
    match (tools.next(), tools.next()) {
        (None, _) => Ok(None),
        (Some(Some(tool)), other) if other.is_none_or(|other| other == Some(tool)) => Ok(Some(tool)),
        (Some(_), _) => Err(ToolInDoubt),
    }
}

fn given_in<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    object.get(key).filter(|value| !value.is_null())
}

/// Whether every option has an id, a name, and a kind, so none was left out, and
/// nothing else, which could say how far its answer reaches.
fn options_read(options: Option<&Value>) -> bool {
    let keys = ["optionId", "name", "kind"];
    let text = |option: &Value, key: &str| option.get(key).is_some_and(Value::is_string);
    options.and_then(Value::as_array).is_some_and(|options| {
        options.iter().all(|option| option.as_object().is_some_and(|option| only(option, &keys)) && keys.into_iter().all(|key| text(option, key)))
    })
}

/// Whether a permission request is of one call, its input, and its options,
/// with nothing else in it: no content, place, or output, no key that isn't
/// known, and each option an id of its own with its name and kind. What the
/// agent words (titles, a description) may be there; nothing reads it.
pub fn bare(params: &Value) -> bool {
    let Some(request) = params.as_object() else {
        return false;
    };
    let Some(call) = request.get("toolCall").and_then(Value::as_object) else {
        return false;
    };
    let known = ["sessionUpdate", "toolCallId", "name", "title", "kind", "status", "rawInput", "args", "content", "locations", "_meta"];
    only(request, &["sessionId", "toolCall", "options", "_meta"])
        && within(request.get("_meta"), &["jetbrains"], |meta| air_only(meta, &["version", "permission"]))
        && request.get("_meta").is_none_or(|meta| {
            let record = meta.pointer("/jetbrains/air/permission");
            within(record, &["version", "title", "description"], |_| true)
        })
        && only(call, &known)
        && ["content", "locations"].iter().all(|key| match call.get(*key) {
            None | Some(Value::Null) => true,
            Some(Value::Array(items)) => items.is_empty(),
            Some(Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_)) => false,
        })
        // Antigravity says its input twice.
        && call.get("args").is_none_or(|args| call.get("rawInput") == Some(args))
        && within(call.get("_meta"), &["claudeCode", "jetbrains", "is_mcp_tool_call"], |meta| {
            within(meta.get("claudeCode"), &["toolName"], |_| true) && air_only(meta, &["version", "mcp"])
        })
        && options(request.get("options"))
}

/// Whether each option is an id, a name, and a kind, and no id is another's.
fn options(options: Option<&Value>) -> bool {
    let Some(options) = options.and_then(Value::as_array) else {
        return false;
    };
    let mut ids = Vec::new();
    options.iter().all(|option| {
        let text = |key: &str| option.get(key).and_then(Value::as_str);
        let Some(id) = text("optionId") else {
            return false;
        };
        let new = !ids.contains(&id);
        ids.push(id);
        new && text("name").is_some()
            && text("kind").is_some()
            && option.as_object().is_some_and(|option| only(option, &["optionId", "name", "kind"]))
    })
}

/// Whether AIR's records in `meta` are among `keys`.
fn air_only(meta: &Map<String, Value>, keys: &[&str]) -> bool {
    within(meta.get("jetbrains"), &["air"], |jetbrains| within(jetbrains.get("air"), keys, |_| true))
}

/// Whether `value` is absent, `null`, or an object with no key but `keys`
/// that `inner` holds of.
fn within(value: Option<&Value>, keys: &[&str], inner: impl FnOnce(&Map<String, Value>) -> bool) -> bool {
    match value {
        None | Some(Value::Null) => true,
        Some(Value::Object(object)) => only(object, keys) && inner(object),
        Some(Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_)) => false,
    }
}

fn only(object: &Map<String, Value>, keys: &[&str]) -> bool {
    object.keys().all(|key| keys.contains(&key.as_str()))
}

/// The value at `key`, `null` being left out as everywhere in v1.
fn given<'a>(object: &'a Value, key: &str) -> Option<&'a Value> {
    object.get(key).filter(|value| !value.is_null())
}

/// Claude's names of the call: every one that is there says the same, and
/// one of the two that its captures pin is.
fn claude(call: &Value) -> Said<McpCall> {
    let meta = given(call, "_meta");
    let code = meta.and_then(|meta| given(meta, "claudeCode"));
    let own = match code {
        None => Said::Nothing,
        Some(code) if code.is_object() => given(code, "toolName").map_or(Said::Nothing, joined),
        Some(_) => Said::Unreadable,
    };
    let record = match meta.map_or(AirRecord::Absent, air::mcp_call) {
        AirRecord::Absent => Said::Nothing,
        AirRecord::Read((server, tool)) => Said::Is(McpCall { server, tool }),
        AirRecord::Unread { .. } => Said::Unreadable,
    };
    let marked = meta.and_then(|meta| given(meta, "is_mcp_tool_call")).is_none_or(|mark| *mark == Value::Bool(true));
    let name = given(call, "name").map_or(Said::Nothing, joined);
    match (own, record) {
        (Said::Nothing, Said::Nothing) if name == Said::Nothing => Said::Nothing,
        (Said::Is(said), Said::Nothing) | (Said::Nothing, Said::Is(said)) if marked && agrees(&name, &said) => Said::Is(said),
        (Said::Is(own), Said::Is(record)) if marked && own == record && agrees(&name, &own) => Said::Is(own),
        (Said::Nothing | Said::Unreadable | Said::Is(_), Said::Nothing | Said::Unreadable | Said::Is(_)) => Said::Unreadable,
    }
}

fn agrees(name: &Said<McpCall>, call: &McpCall) -> bool {
    match name {
        Said::Nothing => true,
        Said::Is(name) => name == call,
        Said::Unreadable => false,
    }
}

/// `mcp__SERVER__TOOL`, as Claude Code joins the two.
fn joined(name: &Value) -> Said<McpCall> {
    name.as_str()
        .and_then(|name| name.strip_prefix("mcp__")?.split_once("__"))
        .map_or(Said::Unreadable, |(server, tool)| Said::Is(McpCall { server: server.to_owned(), tool: tool.to_owned() }))
}

/// Codex's `{server, tool, arguments}`, which only an MCP call's input is.
fn codex(call: &Value, input: &Value) -> McpSaid {
    let marked = call.pointer("/_meta/is_mcp_tool_call") == Some(&Value::Bool(true));
    wrapped(input, ["server", "tool", "arguments"], marked)
}

/// Antigravity's `{ServerName, ToolName, Arguments}`, the input of its own
/// tool that calls MCP ones. It says the same in `args`.
fn antigravity(call: &Value, input: &Value) -> McpSaid {
    let same = given(call, "args").is_none_or(|args| args == input);
    wrapped(input, ["ServerName", "ToolName", "Arguments"], same)
}

/// An input that is exactly a server, a tool, and its arguments, under
/// `keys`; anything else isn't readable.
fn wrapped(input: &Value, keys: [&str; 3], sound: bool) -> McpSaid {
    let [server, tool, arguments] = keys;
    let text = |key: &str| input.get(key).and_then(Value::as_str).map(str::to_owned);
    let exact = input.as_object().is_some_and(|input| input.len() == keys.len());
    match (text(server), text(tool), input.get(arguments)) {
        (Some(server), Some(tool), Some(arguments)) if exact && sound => {
            McpSaid { call: Said::Is(McpCall { server, tool }), input: send(arguments) }
        }
        _ => McpSaid { call: Said::Unreadable, input: Said::Unreadable },
    }
}

/// The input of `send_files`: 1 to 20 paths and at most a caption, as the
/// tool itself takes them, and no other key.
fn send(input: &Value) -> Said<SendForm> {
    let read = || {
        let object = input.as_object().filter(|object| only(object, &["files", "caption"]))?;
        let files = object.get("files")?.as_array()?;
        let files: Vec<String> = files.iter().map(|path| path.as_str().map(str::to_owned)).collect::<Option<_>>()?;
        let bounded = (1..=MAX_SEND_FILES).contains(&files.len()) && files.iter().all(|path| path.len() <= MAX_SEND_PATH);
        let caption = match object.get("caption") {
            None | Some(Value::Null) => None,
            Some(caption) => Some(caption.as_str()?.to_owned()),
        };
        bounded.then_some(SendForm { files, caption })
    };
    read().map_or(Said::Unreadable, Said::Is)
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{self, json};

    use super::*;

    const SERVER: &str = "brindle-3f9c2a1b";

    fn ours() -> Said<McpCall> {
        Said::Is(McpCall { server: SERVER.into(), tool: "send_files".into() })
    }

    fn a_file() -> Said<SendForm> {
        Said::Is(SendForm { files: vec!["/p/a.png".into()], caption: Some("Done".into()) })
    }

    fn input() -> Value {
        json!({"files": ["/p/a.png"], "caption": "Done"})
    }

    fn claudes() -> Value {
        let joined = format!("mcp__{SERVER}__send_files");
        json!({"toolCallId": "c1", "name": joined, "title": "t", "rawInput": input(), "_meta": {
            "claudeCode": {"toolName": joined}, "is_mcp_tool_call": true,
            "jetbrains": {"air": {"version": 1, "mcp": {"server": SERVER, "tool": "send_files"}}}}})
    }

    fn codexs() -> Value {
        json!({"toolCallId": "c1", "title": "t", "_meta": {"is_mcp_tool_call": true},
            "rawInput": {"server": SERVER, "tool": "send_files", "arguments": input()}})
    }

    fn antigravitys() -> Value {
        let wrapped = json!({"ServerName": SERVER, "ToolName": "send_files", "Arguments": input()});
        json!({"toolCallId": "c1", "name": "call_mcp_tool", "title": "MCP Tool send_files", "rawInput": wrapped, "args": wrapped})
    }

    /// `value` with `change` made at `pointer`; `null` takes the key out.
    fn with(mut value: Value, pointer: &str, change: Value) -> Value {
        let (parent, key) = pointer.rsplit_once('/').expect("a pointer");
        let parent = value.pointer_mut(parent).and_then(Value::as_object_mut).expect("an object");
        if change.is_null() {
            parent.remove(key);
        } else {
            parent.insert(key.to_owned(), change);
        }
        value
    }

    /// The params with a tool call in a captured log's lines from the agent.
    /// The mask left `?` for Antigravity's `args`, which every earlier
    /// capture of it has equal to `rawInput`: they are here too.
    fn params_of(log: &str) -> Vec<Value> {
        log.lines()
            .filter_map(|line| line.strip_prefix("a>c\t"))
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter_map(|mut message| message.get_mut("params").map(Value::take))
            .map(|mut params| {
                let key = if params.get("toolCall").is_some() { "toolCall" } else { "update" };
                if let Some(call) = params.get_mut(key).filter(|call| call.get("args") == Some(&json!("?"))) {
                    call["args"] = call["rawInput"].clone();
                }
                params
            })
            .collect()
    }

    /// The tool calls in them.
    fn captured(log: &str) -> Vec<Value> {
        params_of(log)
            .into_iter()
            .filter_map(|params| params.get("toolCall").or_else(|| params.get("update")).cloned())
            .filter(|call| call.get("toolCallId").is_some())
            .collect()
    }

    #[test]
    fn antigravity_says_its_input_twice_in_every_earlier_capture() {
        let mut seen = 0;
        for log in [
            include_str!("../../../tests/fixtures/acp/antigravity-1.5.16-edit-run.log"),
            include_str!("../../../tests/fixtures/acp/antigravity-1.5.27-air-background-bash.log"),
        ] {
            for call in captured(log).iter().filter(|call| call.get("args").is_some()) {
                assert_eq!(call["args"], call["rawInput"]);
                seen += 1;
            }
        }
        assert!(seen > 4, "{seen}");
    }

    #[test]
    fn each_agents_way_names_the_server_the_tool_and_the_input() {
        let read = |said: McpSaid| assert_eq!((said.call, said.input), (ours(), a_file()));
        read(ways(&claudes()).claude);
        read(ways(&codexs()).codex);
        read(ways(&antigravitys()).antigravity);
        // Claude's first line has no input, and its next one no name.
        let first = ways(&with(claudes(), "/rawInput", Value::Null)).claude;
        assert_eq!((first.call, first.input), (ours(), Said::Nothing));
        let next = ways(&json!({"toolCallId": "c1", "rawInput": input()})).claude;
        assert_eq!((next.call, next.input), (Said::Nothing, a_file()));
        // Either of Claude's two pinned names is enough.
        for gone in ["/_meta/claudeCode", "/_meta/jetbrains", "/name", "/_meta/is_mcp_tool_call"] {
            assert_eq!(ways(&with(claudes(), gone, Value::Null)).claude.call, ours(), "{gone}");
        }
    }

    /// Task 1.2's captures: Claude's and Codex's calls read whole. For
    /// Antigravity the capture shows the keys and not the values, so its
    /// lines are read as naming something else.
    #[test]
    fn the_captured_calls_read() {
        let claude = captured(include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.119.2-send-files-c.log"));
        let named = claude.iter().filter(|call| matches!(ways(call).claude.call, Said::Is(_))).count();
        let sent = claude.iter().filter(|call| matches!(ways(call).claude.input, Said::Is(_))).count();
        assert_eq!((named, sent), (3, 3), "live, replayed, and live again");
        let codex = captured(include_str!("../../../tests/fixtures/acp/codex-acp-2.17.0-send-files-c.log"));
        let read: Vec<McpSaid> = codex.iter().map(|call| ways(call).codex).filter(|said| said.call != Said::Nothing).collect();
        let whole = |said: &McpSaid| match (&said.call, &said.input) {
            (Said::Is(call), Said::Is(form)) => call.tool == "send_files" && form.files == ["C:\\proj\\chart.png"],
            _ => false,
        };
        assert_eq!(read.iter().filter(|said| whole(said)).count(), 4);
        let antigravity = captured(include_str!("../../../tests/fixtures/acp/antigravity-1.6.1-send-files-c.log"));
        let keyed: Vec<&Value> = antigravity.iter().filter(|call| call.pointer("/rawInput/ServerName").is_some()).collect();
        assert_eq!(keyed.len(), 16);
        for call in keyed {
            let keys: Vec<&String> = call["rawInput"].as_object().expect("an object").keys().collect();
            assert_eq!(keys, ["Arguments", "ServerName", "ToolName"]);
            assert_eq!(ways(call).antigravity.call, Said::Is(McpCall { server: "?".into(), tool: "?".into() }));
            assert_eq!(ways(call).antigravity.input, Said::Unreadable);
        }
    }

    /// Never a title, a kind, or a name in another's place.
    #[test]
    fn a_title_names_nothing() {
        let titled = json!({"toolCallId": "c1", "title": format!("mcp__{SERVER}__send_files"), "kind": "other", "status": "pending"});
        assert_eq!(ways(&titled), McpWays::default());
        // One agent's structure is another's arguments.
        assert_eq!(ways(&codexs()).claude, McpSaid { call: Said::Nothing, input: Said::Unreadable });
        assert_eq!(ways(&codexs()).antigravity.call, Said::Unreadable);
        assert_eq!(ways(&antigravitys()).codex.call, Said::Unreadable);
    }

    #[test]
    fn a_name_that_is_missing_of_another_type_or_at_odds_isnt_read() {
        let other = format!("mcp__{SERVER}__other");
        for (pointer, change) in [
            ("/_meta/claudeCode/toolName", json!(other)),
            ("/_meta/claudeCode/toolName", json!("Bash")),
            ("/_meta/claudeCode/toolName", json!(["mcp__a__b"])),
            ("/_meta/claudeCode", json!("mcp__a__b")),
            ("/name", json!(other)),
            ("/name", json!(7)),
            ("/_meta/jetbrains/air/mcp/server", json!("brindle-3F9C2A1B")),
            ("/_meta/jetbrains/air/mcp/tool", json!(1)),
            ("/_meta/jetbrains/air/mcp", json!("x")),
            ("/_meta/jetbrains/air/version", json!(2)),
            ("/_meta/is_mcp_tool_call", json!(false)),
        ] {
            assert_eq!(ways(&with(claudes(), pointer, change.clone())).claude.call, Said::Unreadable, "{pointer} {change}");
        }
        // `name` alone is in no capture.
        assert_eq!(ways(&with(claudes(), "/_meta", Value::Null)).claude.call, Said::Unreadable);
        for (pointer, change) in [
            ("/rawInput/server", Value::Null),
            ("/rawInput/server", json!([SERVER])),
            ("/rawInput/tool", json!(null)),
            ("/rawInput/more", json!(1)),
            ("/rawInput", json!("x")),
            ("/_meta/is_mcp_tool_call", Value::Null),
            ("/_meta/is_mcp_tool_call", json!("true")),
        ] {
            assert_eq!(ways(&with(codexs(), pointer, change.clone())).codex.call, Said::Unreadable, "{pointer} {change}");
        }
        for (pointer, change) in [
            ("/rawInput/ServerName", Value::Null),
            ("/rawInput/toolName", json!("send_files")),
            ("/rawInput/server\u{200b}Name", json!("x")),
            ("/args", json!({"ServerName": SERVER})),
        ] {
            assert_eq!(ways(&with(antigravitys(), pointer, change.clone())).antigravity.call, Said::Unreadable, "{pointer} {change}");
        }
    }

    /// `agents-permission-rules`, task 4.1: a sign of an MCP call is seen
    /// though the call can't be read, and none is where there is none.
    #[test]
    fn a_sign_of_an_mcp_call_is_seen_whether_or_not_it_reads() {
        let marks = |call: &Value| ways(call).marked;
        for call in [claudes(), codexs(), antigravitys()] {
            assert!(marks(&call), "{call}");
        }
        for (call, pointer, change) in [
            (claudes(), "/_meta/claudeCode/toolName", json!("Bash")),
            (claudes(), "/_meta", Value::Null),
            (claudes(), "/_meta/jetbrains/air/mcp", json!("x")),
            (codexs(), "/rawInput/more", json!(1)),
            (codexs(), "/_meta", Value::Null),
            (antigravitys(), "/rawInput/ServerName", Value::Null),
        ] {
            assert!(marks(&with(call, pointer, change.clone())), "{pointer} {change}");
        }
        for call in [
            json!({"toolCallId": "c1", "name": "Bash", "rawInput": {"command": "ls"}, "_meta": {"claudeCode": {"toolName": "Bash"}}}),
            json!({"toolCallId": "c1", "title": "mcp__a__b", "rawInput": {"server": "a"}}),
            json!({"toolCallId": "c1", "rawInput": "mcp__a__b"}),
        ] {
            assert!(!marks(&call), "{call}");
        }
    }

    /// The same: Claude's joined name is one server and one tool only where
    /// nothing else fits, or AIR's record says which.
    #[test]
    fn a_joined_name_that_splits_in_two_ways_is_in_doubt() {
        let named = |name: &str| json!({"toolCallId": "c1", "_meta": {"claudeCode": {"toolName": name}}});
        for name in ["mcp__github__get_issue", "Bash", "mcp__a__b"] {
            assert!(!ways(&named(name)).split_in_doubt, "{name}");
        }
        for name in ["mcp__a__b__c", "mcp____b", "mcp__a__", "mcp__a___b", "mcp__a____b"] {
            assert!(ways(&named(name)).split_in_doubt, "{name}");
        }
        let recorded = json!({"toolCallId": "c1", "_meta": {"claudeCode": {"toolName": "mcp__a__b__c"},
            "jetbrains": {"air": {"version": 1, "mcp": {"server": "a", "tool": "b__c"}}}}});
        assert!(!ways(&recorded).split_in_doubt);
    }

    /// The same: a request is whole only when nothing of it was dropped or
    /// isn't known. Every captured one is.
    #[test]
    fn a_request_with_a_field_that_is_dropped_or_unknown_isnt_whole() {
        for call in [claudes(), codexs(), antigravitys(), json!({"toolCallId": "c1", "kind": "edit", "title": null, "rawInput": null})] {
            assert!(whole(&asked(call)));
        }
        for (pointer, change) in [
            ("/more", json!(1)),
            ("/toolCall", Value::Null),
            ("/toolCall/more", json!(1)),
            ("/toolCall/kind", json!("teleport")),
            ("/toolCall/kind", json!(7)),
            ("/toolCall/title", json!(["rm"])),
            ("/toolCall/args", json!({"files": ["/other"]})),
            ("/options", json!("x")),
            ("/options", json!([{"optionId": "a", "name": "A", "kind": "allow_once"}, {"optionId": "b", "kind": "reject_once"}])),
            ("/options", json!([{"optionId": 1, "name": "A", "kind": "allow_once"}])),
            ("/options", json!([7])),
        ] {
            assert!(!whole(&with(asked(claudes()), pointer, change.clone())), "{pointer} {change}");
        }
        assert!(!whole(&json!([])));
    }

    #[test]
    fn an_input_that_isnt_the_sends_form_isnt_read() {
        let long = "p".repeat(MAX_SEND_PATH + 1);
        for input in [
            json!({}),
            json!({"files": []}),
            json!({"files": "/p/a.png"}),
            json!({"files": ["/p/a.png", 7]}),
            json!({"files": vec!["p"; MAX_SEND_FILES + 1]}),
            json!({"files": [long]}),
            json!({"files": ["/p/a.png"], "caption": 7}),
            json!({"files": ["/p/a.png"], "command": "rm"}),
            json!({"files": ["/p/a.png"], "Caption": "x"}),
            json!(["/p/a.png"]),
            json!("{\"files\": [\"/p/a.png\"]}"),
        ] {
            assert_eq!(ways(&json!({"rawInput": input})).claude.input, Said::Unreadable, "{input}");
        }
        let plain = ways(&json!({"rawInput": {"files": ["a"], "caption": null}})).claude.input;
        assert_eq!(plain, Said::Is(SendForm { files: vec!["a".into()], caption: None }));
    }

    fn asked(call: Value) -> Value {
        json!({"sessionId": "s1", "toolCall": call, "options": [
            {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
            {"optionId": "deny", "name": "Deny", "kind": "reject_once"}]})
    }

    #[test]
    fn a_request_with_anything_beside_the_call_isnt_bare() {
        for call in [claudes(), codexs(), antigravitys()] {
            assert!(bare(&asked(call)));
        }
        let presented = with(asked(claudes()), "/_meta", json!({"jetbrains": {"air": {"version": 1,
            "permission": {"version": 1, "title": "Send?", "description": "Reason"}}}}));
        assert!(bare(&presented));
        // The captured requests are, whatever their values were.
        let requests = params_of(include_str!("../../../tests/fixtures/acp/antigravity-1.6.1-send-files-a.log"));
        let requests: Vec<&Value> = requests.iter().filter(|params| params.get("toolCall").is_some()).collect();
        assert_eq!(requests.len(), 4);
        assert!(requests.iter().all(|params| bare(params)));
        for (pointer, change) in [
            ("/more", json!(1)),
            ("/toolCall", Value::Null),
            ("/toolCall/content", json!([{"type": "diff", "path": "/a", "newText": "x"}])),
            ("/toolCall/content", json!("x")),
            ("/toolCall/locations", json!([{"path": "/etc/passwd"}])),
            ("/toolCall/rawOutput", json!("x")),
            ("/toolCall/toolcallid", json!("c2")),
            ("/toolCall/args", json!({"files": ["/other"]})),
            ("/toolCall/_meta/more", json!(1)),
            ("/toolCall/_meta/claudeCode/parentToolUseId", json!("x")),
            ("/toolCall/_meta/jetbrains/air/commandTitle", json!("Run rm")),
            ("/_meta", json!({"codex": {"more": true}})),
            ("/_meta", json!({"jetbrains": {"air": {"version": 1, "permission": {"version": 1, "title": "t", "defaultToNo": true}}}})),
            ("/options", json!("x")),
            ("/options", json!([{"optionId": "a", "name": "A", "kind": "allow_once"}, {"optionId": "a", "name": "B", "kind": "allow_always"}])),
            ("/options", json!([{"optionId": "a", "name": "A", "kind": "allow_once", "scope": "all"}])),
            ("/options", json!([{"optionId": "a", "kind": "allow_once"}])),
            ("/options", json!([{"optionId": 1, "name": "A", "kind": "allow_once"}])),
        ] {
            assert!(!bare(&with(asked(claudes()), pointer, change.clone())), "{pointer} {change}");
        }
        assert!(!bare(&json!([])));
    }
}
