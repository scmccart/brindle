//! Every field that a capture shows in a tool call, in a permission request's
//! `toolCall`, and in the request's own `_meta` (OpenSpec change
//! `agents-permission-rules`, design decision 5). A permission rule allows
//! nothing of a line with another one, at any depth, or with a value of another
//! kind in one of these: nobody knows what it says, and it may say what is
//! done.
//!
//! - ACP leaves `_meta` open, and agents put what they do in it, so its keys are
//!   pinned as the rest are.
//! - The inputs and the output are `Any` here. What an input holds is the rules'
//!   to read (`brindle-rules` has the list of each act), and an output only
//!   says what was done.
//! - A text whose value says what is done is pinned by its values: a diff's kind,
//!   its patch's format, AIR's versions, and the name of the agent's own tool
//!   ([`tool`]), which the reducer holds against the call's kind. A `delete` of a file is no `update` of it. Other texts
//!   are what the agent words, or are compared where the rules read them (a path,
//!   a terminal's id and directory, an MCP tool's names).
//! - `null` says nothing in a field that is known, as everywhere in v1.
//! - An agent's next version with a new field here is asked about until a
//!   capture of it is added.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use brindle_remote_protocol::serde_json::{Map, Value};
use brindle_transcript::ToolKind;

use crate::acp::forms::OwnTool;

/// What a value may be.
enum Shape {
    Any,
    Text,
    Flag,
    Number,
    /// One of these texts, where another would say that something else is done.
    One(&'static [&'static str]),
    /// AIR's only version so far. In a later one its fields may say another
    /// thing.
    Version,
    /// A line of a file: no number below none, and none past what is kept.
    Line,
    /// An object with none but these fields.
    Fields(&'static [(&'static str, Shape)]),
    Each(&'static Shape),
    /// A content item, by its `type`.
    Item,
}

use Shape::{Any, Each, Fields, Flag, Item, Line, Number, One, Text, Version};

/// A call, its update, or a request's `toolCall`.
const CALL: Shape = Fields(&[
    ("sessionUpdate", One(&["tool_call", "tool_call_update"])),
    ("toolCallId", Text),
    ("name", Text),
    ("title", Text),
    ("kind", Text),
    ("status", Text),
    ("rawInput", Any),
    ("rawOutput", Any),
    // Antigravity says its input twice.
    ("args", Any),
    ("content", Each(&Item)),
    ("locations", Each(&Fields(&[("path", Text), ("line", Line)]))),
    ("_meta", CALL_META),
]);

const CALL_META: Shape = Fields(&[
    // Claude's.
    ("claudeCode", Fields(&[("toolName", Text), ("nonExecutionKind", Text), ("parentToolUseId", Text), ("toolResponse", Any)])),
    ("is_mcp_tool_call", Flag),
    // Codex's terminals. No capture of one names its command.
    ("terminal_info", Fields(&[("terminal_id", Text), ("cwd", Text)])),
    ("terminal_output_delta", Fields(&[("terminal_id", Text), ("data", Text)])),
    ("terminal_exit", Fields(&[("terminal_id", Text), ("exit_code", Number), ("signal", Text)])),
    (
        "jetbrains",
        Fields(&[(
            "air",
            Fields(&[
                ("version", Version),
                ("commandTitle", Text),
                ("mcp", Fields(&[("server", Text), ("tool", Text)])),
                ("skill", Fields(&[("name", Text), ("path", Text)])),
                ("asyncTasks", Fields(&[("backgrounded", Flag)])),
            ]),
        )]),
    ),
]);

const DIFF: Shape = Fields(&[
    ("type", Text),
    ("path", Text),
    ("oldText", Text),
    ("newText", Text),
    (
        "_meta",
        Fields(&[
            // Codex's. A delete or a move isn't the change that is shown.
            ("kind", One(&["add", "update"])),
            (
                "jetbrains",
                Fields(&[(
                    "air",
                    Fields(&[("version", Version), ("diffPatch", Fields(&[("version", Version), ("format", One(&["git_patch"])), ("text", Text)]))]),
                )]),
            ),
        ]),
    ),
]);

const TEXT: Shape = Fields(&[("type", Text), ("content", Fields(&[("type", One(&["text"])), ("text", Text)]))]);

const TERMINAL: Shape = Fields(&[("type", Text), ("terminalId", Text)]);

/// A request's own.
const REQUEST_META: Shape = Fields(&[
    ("github.com/copilot", Fields(&[("readOnly", Flag)])),
    (
        "jetbrains",
        Fields(&[("air", Fields(&[("version", Version), ("permission", Fields(&[("version", Version), ("title", Text), ("description", Text)]))]))]),
    ),
]);

/// The agents' own tools, by the names they give them, each with the kinds that
/// a call of it has: what a name says is done, beside the kind that a rule goes
/// by.
const TOOLS: &[OwnTool] = &[
    // Claude's. Its `WebFetch`'s input (`url` and `prompt`) is the only one of a
    // fetch that a rule allows. Its `Grep` and `WebSearch` are captured and
    // aren't here: their inputs have fields that no act knows.
    OwnTool { name: "Read", kinds: &[ToolKind::Read] },
    OwnTool { name: "Edit", kinds: &[ToolKind::Edit] },
    OwnTool { name: "Write", kinds: &[ToolKind::Edit] },
    OwnTool { name: "Bash", kinds: &[ToolKind::Execute] },
    OwnTool { name: "PowerShell", kinds: &[ToolKind::Execute] },
    OwnTool { name: "Glob", kinds: &[ToolKind::Search] },
    OwnTool { name: "WebFetch", kinds: &[ToolKind::Fetch] },
    // Which no rule allows, and says so as a plan.
    OwnTool { name: "ExitPlanMode", kinds: &[ToolKind::SwitchMode] },
    // Codex's, which reads files with it too.
    OwnTool { name: "exec_command", kinds: &[ToolKind::Execute, ToolKind::Read] },
    // Antigravity's.
    OwnTool { name: "read_file", kinds: &[ToolKind::Read] },
    OwnTool { name: "edit_file", kinds: &[ToolKind::Edit] },
    OwnTool { name: "write_file", kinds: &[ToolKind::Edit] },
    OwnTool { name: "run_command", kinds: &[ToolKind::Execute] },
];

/// The agent's own tool of this name. One that isn't here, and isn't an MCP
/// server's, is one that nobody knows.
pub fn tool(name: &str) -> Option<OwnTool> {
    TOOLS.iter().find(|tool| tool.name == name).copied()
}

/// Whether `call` has only fields that are known, each with a value of its kind.
pub fn call(call: &Map<String, Value>) -> bool {
    fits(&CALL, call)
}

/// Whether a request's `_meta` has only what is known.
pub fn request_meta(meta: Option<&Value>) -> bool {
    meta.is_none_or(|meta| is(&REQUEST_META, meta))
}

/// Whether the notification of a call holds nothing beside it.
pub fn is_bare_update(params: &Value) -> bool {
    params.as_object().is_some_and(|params| params.keys().all(|key| key == "sessionId" || key == "update"))
}

fn fits(shape: &Shape, object: &Map<String, Value>) -> bool {
    match shape {
        Fields(known) => object.iter().all(|(key, value)| known.iter().find(|(name, _)| name == key).is_some_and(|(_, shape)| is(shape, value))),
        Any => true,
        Text | Flag | Number | One(_) | Version | Line | Each(_) | Item => false,
    }
}

fn is(shape: &Shape, value: &Value) -> bool {
    if value.is_null() {
        return true;
    }
    match shape {
        Any => true,
        Text => value.is_string(),
        Flag => value.is_boolean(),
        Number => value.is_number(),
        One(texts) => value.as_str().is_some_and(|text| texts.contains(&text)),
        Version => value.as_u64() == Some(1),
        Line => value.as_u64().is_some_and(|line| u32::try_from(line).is_ok()),
        Fields(_) => value.as_object().is_some_and(|object| fits(shape, object)),
        Each(each) => value.as_array().is_some_and(|items| items.iter().all(|item| is(each, item))),
        Item => match value.get("type").and_then(Value::as_str) {
            Some("diff") => is(&DIFF, value),
            Some("content") => is(&TEXT, value),
            Some("terminal") => is(&TERMINAL, value),
            Some(_) | None => false,
        },
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{self, json};

    use super::*;

    fn known(value: &Value) -> bool {
        call(value.as_object().expect("an object"))
    }

    /// Everything that an agent of the captures said of a call is known, but
    /// for the ones whose values were masked as they were captured.
    #[test]
    fn every_captured_call_is_known() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/acp");
        let mut calls = 0;
        for file in std::fs::read_dir(dir).expect("the captures") {
            let path = file.expect("a file").path();
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let is_capture = ["agy-", "antigravity-", "claude-", "codex-", "copilot-"].iter().any(|agent| name.starts_with(agent));
            if !is_capture || path.extension().is_none_or(|end| end != "log") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("its text");
            for line in text.lines().filter_map(|line| line.strip_prefix("a>c\t")).filter_map(|line| serde_json::from_str::<Value>(line).ok()) {
                let params = &line["params"];
                let said = match line["method"].as_str() {
                    Some("session/update") if params["update"]["sessionUpdate"].as_str().is_some_and(|kind| kind.starts_with("tool_call")) => {
                        assert!(is_bare_update(params), "{name}: {params}");
                        &params["update"]
                    }
                    Some("session/request_permission") => {
                        assert!(request_meta(params.get("_meta")), "{name}: {params}");
                        &params["toolCall"]
                    }
                    Some(_) | None => continue,
                };
                calls += 1;
                let is_masked = said["locations"].is_string();
                assert!(is_masked || known(said), "{name}: {said}");
            }
        }
        assert!(calls > 1000, "{calls}");
    }

    #[test]
    fn a_field_that_no_capture_has_isnt_known_at_any_depth() {
        let whole = json!({"toolCallId": "c1", "title": null, "kind": "edit", "rawInput": {"any": ["thing"]}, "locations": [{"path": "/a", "line": 1}],
            "content": [{"type": "diff", "path": "/a", "oldText": null, "newText": "b"}, {"type": "terminal", "terminalId": "t"},
                {"type": "content", "content": {"type": "text", "text": "x"}}],
            "_meta": {"claudeCode": {"toolName": "Edit", "toolResponse": {"any": 1}}, "jetbrains": {"air": {"version": 1}}}});
        assert!(known(&whole));
        for (pointer, value) in [
            ("", json!({"later": null})),
            ("/locations/0", json!({"also": 1})),
            ("/locations/0", json!({"line": -1})),
            ("/locations/0", json!({"line": 1.5})),
            ("/locations/0", json!({"line": 4_294_967_296_u64})),
            ("/locations/0", json!({"path": 7})),
            ("/content/0", json!({"moveTo": "/b"})),
            ("/content/0", json!({"type": "later"})),
            ("/content/0", json!({"terminalId": "t"})),
            ("/content/1", json!({"path": "/b"})),
            ("/content/2/content", json!({"uri": "/b"})),
            // Known fields, with a value that says another thing.
            ("", json!({"sessionUpdate": "tool_call_patch"})),
            ("/content/0", json!({"_meta": {"kind": "delete"}})),
            ("/content/0", json!({"_meta": {"kind": "move"}})),
            ("/content/0", json!({"_meta": {"kind": ""}})),
            ("/content/0", json!({"_meta": {"jetbrains": {"air": {"diffPatch": {"version": 1, "format": "later"}}}}})),
            ("/content/0", json!({"_meta": {"jetbrains": {"air": {"diffPatch": {"version": 2, "format": "git_patch"}}}}})),
            ("/content/2/content", json!({"type": "later"})),
            ("/_meta/jetbrains/air", json!({"version": 2})),
            ("/_meta", json!({"later": 1})),
            ("/_meta", json!({"jetbrains": 1})),
            ("/_meta/claudeCode", json!({"later": 1})),
            ("/_meta/jetbrains", json!({"later": 1})),
            ("/_meta/jetbrains/air", json!({"later": 1})),
        ] {
            let mut odd = whole.clone();
            let place = odd.pointer_mut(pointer).and_then(Value::as_object_mut).expect("an object");
            place.extend(value.as_object().expect("an object").clone());
            assert!(!known(&odd), "{pointer} {value}");
        }
        assert!(request_meta(None) && request_meta(Some(&json!({"github.com/copilot": {"readOnly": true}}))));
        assert!(!request_meta(Some(&json!({"github.com/copilot": {"command": "rm"}}))) && !request_meta(Some(&json!([]))));
        assert!(!request_meta(Some(&json!({"jetbrains": {"air": {"version": 2}}}))));
        for kind in ["add", "update"] {
            assert!(known(&json!({"content": [{"type": "diff", "_meta": {"kind": kind}}]})), "{kind}");
        }
        assert_eq!(tool("Bash").map(|tool| tool.kinds), Some([ToolKind::Execute].as_slice()));
        assert!(tool("Remove").is_none() && tool("bash").is_none());
        assert!(!is_bare_update(&json!({"sessionId": "s", "update": {}, "later": 1})));
    }
}
