//! Each line the core writes to an ACP v1 agent ([`encode`] of a
//! [`Request`]), one line ending in `\n` (design decisions 4, 8 and 11 of
//! `agents-sessions`).
//!
//! The lines are written here, not through the schema crate's types: the
//! crate encodes `clientCapabilities` with explicit `false` fields, and
//! decision 4 offers nothing but what Brindle does, which since the
//! OpenSpec change `agents-login` is `{"auth":{"terminal":true}}` (a client
//! runs an agent's terminal login methods), and since `agents-commands`
//! also `{"session":{"configOptions":{"boolean":{}}}}` (the zone shows a
//! toggle), and since `agents-plans` `{"plan":{}}` (the zone shows the
//! newer plan forms, `plan_update` and `plan_removed`). Since
//! `agents-air-extensions` (its decision 1) it also offers ACP's
//! `session.compaction` and `session.promptSuggestions`, and always
//! declares JetBrains' AIR extensions ([`AIR`]) in `_meta`, whatever the
//! profile or agent: an agent that doesn't know them ignores the key.
//! Since `agents-form-elicitation` (its decision 2) it offers
//! `{"elicitation":{"form":{}}}`, forms alone: no URL mode. Since
//! `agents-air-session-management` (its decision 1) it offers
//! `session.cursors` ([`SESSION`]) and declares AIR's `sessionIndex` and
//! `sessionRewind`, and writes AIR's `_session/rewind`, `_session/archive`,
//! `_session/unarchive` and `_session/rename`, ACP's `session/fork`, and
//! `session/list`'s index `_meta`. Since
//! `agents-prompt-ghost-text-send-now` it writes the adapters'
//! `_session/steering`, only to an agent whose `initialize` answer offers
//! it. Every string goes through
//! JSON's own escaping, so no line holds a raw newline, and a request id
//! from the agent is echoed as it was sent.

use brindle_remote_protocol::client::{OptionValue, Suggestions};
use brindle_remote_protocol::serde_json::{Map, Value};

use crate::acp::envelope::Id;
use crate::acp::forms::{
    Answer, CommandExit, Continued, ListStage, McpServer, OptionKey, PromptPart, Request, TerminalRefusal,
};
use crate::acp::limits::{MAX_TERMINAL_REQUESTS, MAX_TERMINALS};

/// The AIR declaration in `initialize`'s `clientCapabilities`: version 1,
/// with the capabilities whose records the core reads
/// (`agents-air-extensions` decision 1; the doc is
/// https://github.com/agentclientprotocol/claude-agent-acp/blob/main/docs/air-extensions.md),
/// and `planContentDelta`, whose appended plan text the core reads
/// (`agents-air-codex` decision 1; codex-acp's doc), and `sessionIndex`
/// and `sessionRewind`, the agent's conversation index and its rewind
/// (`agents-air-session-management` decision 1), and
/// `asyncTasks`, whose background tasks and backgrounded marker the core
/// reads, and `nativeSubagentSessions` and `backgroundSubagents`, whose
/// child sessions the core keeps as threads (`agents-air-background-work`
/// decisions 1 and 3).
pub const AIR: &str = r#""_meta":{"jetbrains":{"air":{"version":1,"capabilities":["diffPatch","sessionFailure","recommendedValue","loadReplayEnd","planContentDelta","sessionIndex","sessionRewind","asyncTasks","nativeSubagentSessions","backgroundSubagents"]}}}"#;

/// `initialize`'s `clientCapabilities.session`: boolean options
/// (`agents-commands`), compaction and predicted prompts
/// (`agents-air-extensions`), and ACP's session cursors, without which
/// neither adapter sends a `cursor_update` (`agents-air-session-management`
/// decision 1), and ACP's session notices, without which what an agent has
/// to say comes as text of its own message (`agents-remote-control`
/// decision 1).
pub const SESSION: &str =
    r#""session":{"configOptions":{"boolean":{}},"compaction":{},"promptSuggestions":{},"cursors":{},"notices":{}}"#;

/// The ACP version this module speaks.
pub const VERSION: u16 = 1;

/// The line that writes `request`.
pub fn encode(request: Request<'_>) -> Vec<u8> {
    match request {
        Request::Initialize {
            id,
            version,
            terminals,
        } => {
            // `terminal` only when offered (`agents-client-terminals`
            // decision 1), so the line is otherwise as before.
            let terminal = if terminals { r#","terminal":true"# } else { "" };
            call(
                id,
                "initialize",
                &format!(
                    r#"{{"protocolVersion":{VERSION},"clientCapabilities":{{"auth":{{"terminal":true}},{SESSION},"plan":{{}},"elicitation":{{"form":{{}}}}{terminal},{AIR}}},"clientInfo":{{"name":"brindle","version":{}}}}}"#,
                    quote(version)
                ),
            )
        }
        Request::Authenticate { id, method } => call(
            id,
            "authenticate",
            &format!(r#"{{"methodId":{}}}"#, quote(method)),
        ),
        Request::NewSession {
            id,
            cwd,
            directories,
            suggestions,
            server,
            instructions,
        } => call(
            id,
            "session/new",
            &format!(
                r#"{{"cwd":{}{},"mcpServers":[{}]{}}}"#,
                quote(cwd),
                additional(directories),
                server.map(stdio_server).unwrap_or_default(),
                start_meta(suggestions, instructions)
            ),
        ),
        Request::Continue {
            id,
            how,
            session,
            cwd,
            directories,
            suggestions,
            server,
            instructions,
        } => {
            let method = continue_method(how);
            let params = format!(
                r#"{{"sessionId":{},"cwd":{}{},"mcpServers":[{}]{}}}"#,
                quote(session),
                quote(cwd),
                additional(directories),
                server.map(stdio_server).unwrap_or_default(),
                start_meta(suggestions, instructions)
            );
            call(id, method, &params)
        }
        Request::Prompt { id, session, parts } => call(
            id,
            "session/prompt",
            &format!(r#"{{"sessionId":{},"prompt":[{}]}}"#, quote(session), blocks(parts)),
        ),
        // The adapters' extension (`agents-prompt-ghost-text-send-now`),
        // always with the opt-in, so the agent never starts a turn of its
        // own for it.
        Request::Steer { id, session, parts } => call(
            id,
            "_session/steering",
            &format!(
                r#"{{"sessionId":{},"prompt":[{}],"_meta":{{"steering":{{"idleBehavior":"promptRequired"}}}}}}"#,
                quote(session),
                blocks(parts)
            ),
        ),
        Request::List {
            id,
            cwd,
            cursor,
            index,
        } => {
            let cursor = cursor.map_or_else(String::new, |cursor| format!(r#","cursor":{}"#, quote(cursor)));
            let index = index.map_or("", list_meta);
            call(id, "session/list", &format!(r#"{{"cwd":{}{index}{cursor}}}"#, quote(cwd)))
        }
        // AIR's session management (`agents-air-session-management`,
        // decisions 4 to 7), with the field names the captures sent.
        Request::Rewind { id, session, cursor } => call(
            id,
            "_session/rewind",
            &format!(r#"{{"sessionId":{},"cursorId":{}}}"#, quote(session), quote(cursor)),
        ),
        Request::Fork {
            id,
            session,
            cwd,
            cursor,
        } => {
            // A whole fork leaves `cursorId` out, never `null`.
            let cursor = cursor.map_or_else(String::new, |cursor| format!(r#","cursorId":{}"#, quote(cursor)));
            call(
                id,
                "session/fork",
                &format!(r#"{{"sessionId":{},"cwd":{},"mcpServers":[]{cursor}}}"#, quote(session), quote(cwd)),
            )
        }
        Request::Archive { id, session, archived } => call(
            id,
            if archived { "_session/archive" } else { "_session/unarchive" },
            &format!(r#"{{"sessionId":{}}}"#, quote(session)),
        ),
        Request::Rename { id, session, title } => call(
            id,
            "_session/rename",
            &format!(r#"{{"sessionId":{},"title":{}}}"#, quote(session), quote(title)),
        ),
        // AIR's background work (`agents-air-background-work`, decisions 8
        // and 12), with the field names the captures sent.
        Request::StopTask { id, session, task } => call(
            id,
            "_session/async_task/stop",
            &format!(r#"{{"sessionId":{},"asyncTaskId":{}}}"#, quote(session), quote(task)),
        ),
        Request::Goal { id, session, action } => call(
            id,
            "_session/goal",
            &format!(r#"{{"sessionId":{},"action":{}}}"#, quote(session), quote(action.name())),
        ),
        Request::SetOption {
            id,
            session,
            key,
            value,
        } => {
            let text = match value {
                OptionValue::Choice { value } => quote(value),
                OptionValue::Toggle { on } => quote(if *on { "true" } else { "false" }),
            };
            match (key, value) {
                (OptionKey::Config { id: config }, OptionValue::Toggle { on }) => call(
                    id,
                    "session/set_config_option",
                    &format!(
                        r#"{{"sessionId":{},"configId":{},"type":"boolean","value":{on}}}"#,
                        quote(session),
                        quote(config)
                    ),
                ),
                (OptionKey::Config { id: config }, OptionValue::Choice { .. }) => call(
                    id,
                    "session/set_config_option",
                    &format!(
                        r#"{{"sessionId":{},"configId":{},"value":{text}}}"#,
                        quote(session),
                        quote(config)
                    ),
                ),
                (OptionKey::Modes, _) => call(
                    id,
                    "session/set_mode",
                    &format!(r#"{{"sessionId":{},"modeId":{text}}}"#, quote(session)),
                ),
                (OptionKey::Models, _) => call(
                    id,
                    "session/set_model",
                    &format!(r#"{{"sessionId":{},"modelId":{text}}}"#, quote(session)),
                ),
            }
        }
        Request::SetTitle { id, session, title } => call(
            id,
            "session/set_title",
            &format!(r#"{{"sessionId":{},"title":{}}}"#, quote(session), quote(title)),
        ),
        Request::CloseSession { id, session } => call(
            id,
            "session/close",
            &format!(r#"{{"sessionId":{}}}"#, quote(session)),
        ),
        // No params: no session is needed (capture JOB C).
        Request::QuotaStatus { id } => call(id, "quota/status", "{}"),
        Request::Cancel { session } => line(format!(
            r#"{{"jsonrpc":"2.0","method":"session/cancel","params":{{"sessionId":{}}}}}"#,
            quote(session)
        )),
        Request::Withdraw { id } => line(format!(
            r#"{{"jsonrpc":"2.0","method":"$/cancel_request","params":{{"requestId":{id}}}}}"#
        )),
        Request::PermissionAnswer { id, option } => {
            let outcome = match option {
                Some(option) => {
                    format!(r#"{{"outcome":"selected","optionId":{}}}"#, quote(option))
                }
                None => r#"{"outcome":"cancelled"}"#.to_owned(),
            };
            line(format!(
                r#"{{"jsonrpc":"2.0","id":{},"result":{{"outcome":{outcome}}}}}"#,
                id.encode()
            ))
        }
        // The values as the agent reads them, plain JSON by field key
        // (`agents-form-elicitation`); a decline and a cancel carry none.
        Request::ElicitationAnswer { id, answer } => match answer {
            Answer::Accept(values) => {
                let content: Map<String, Value> =
                    values.iter().map(|(key, value)| (key.clone(), value.to_json())).collect();
                result(id, &format!(r#"{{"action":"accept","content":{}}}"#, Value::Object(content)))
            }
            Answer::Decline => result(id, r#"{"action":"decline"}"#),
            Answer::Cancel => result(id, r#"{"action":"cancel"}"#),
        },
        Request::Error { id, refusal } => {
            let id = id.map_or_else(|| "null".to_owned(), Id::encode);
            line(format!(
                r#"{{"jsonrpc":"2.0","id":{id},"error":{{"code":{},"message":{}}}}}"#,
                refusal.code(),
                quote(refusal.message())
            ))
        }
        Request::TerminalCreated { id, terminal } => {
            result(id, &format!(r#"{{"terminalId":{}}}"#, quote(terminal)))
        }
        Request::TerminalOutput {
            id,
            output,
            truncated,
            exit,
        } => {
            let exit = exit.map_or_else(String::new, |exit| {
                format!(r#","exitStatus":{}"#, exit_status(exit))
            });
            result(
                id,
                &format!(r#"{{"output":{},"truncated":{truncated}{exit}}}"#, quote(output)),
            )
        }
        Request::TerminalExit { id, exit } => result(id, &exit_status(exit)),
        Request::TerminalDone { id } => result(id, "{}"),
        Request::TerminalRefused { id, refusal } => {
            let (code, message) = terminal_refusal(refusal);
            line(format!(
                r#"{{"jsonrpc":"2.0","id":{},"error":{{"code":{code},"message":{}}}}}"#,
                id.encode(),
                quote(&message)
            ))
        }
    }
}

/// `parts` as the content blocks of a `prompt` array.
fn blocks(parts: &[PromptPart<'_>]) -> String {
    let blocks: Vec<String> = parts.iter().map(|part| block(*part)).collect();
    blocks.join(",")
}

/// A terminal request's refusal as its JSON-RPC code and message: `-32602`
/// for what the request got wrong, `-32603` for what the server can't do.
fn terminal_refusal(refusal: TerminalRefusal<'_>) -> (i64, String) {
    match refusal {
        TerminalRefusal::BadParams(why) => (-32602, format!("Invalid params: {why}")),
        TerminalRefusal::Unknown => (-32602, "Invalid params: unknown terminal".to_owned()),
        TerminalRefusal::TooMany => (
            -32603,
            format!("an agent holds at most {MAX_TERMINALS} terminals; release one first"),
        ),
        TerminalRefusal::Busy => (
            -32603,
            format!("at most {MAX_TERMINAL_REQUESTS} terminal requests may wait at once"),
        ),
        TerminalRefusal::StartFailed(why) => (-32603, why.to_owned()),
        TerminalRefusal::Released => (-32603, "the terminal was released".to_owned()),
        TerminalRefusal::Restarted => (
            -32603,
            "the terminal server restarted and ended the command".to_owned(),
        ),
    }
}

/// An exit as v1's `TerminalExitStatus`: the code (a Windows code as its
/// unsigned value), or no code and no signal when none is known.
fn exit_status(exit: CommandExit) -> String {
    match exit.code {
        Some(code) => format!(
            r#"{{"exitCode":{},"signal":null}}"#,
            u32::from_ne_bytes(code.to_ne_bytes())
        ),
        None => r#"{"exitCode":null,"signal":null}"#.to_owned(),
    }
}

/// A result answering the agent's request `id`.
fn result(id: &Id, result: &str) -> Vec<u8> {
    line(format!(
        r#"{{"jsonrpc":"2.0","id":{},"result":{result}}}"#,
        id.encode()
    ))
}

/// The method that continues a conversation as `how` says.
pub fn continue_method(how: Continued) -> &'static str {
    match how {
        Continued::Resume => "session/resume",
        Continued::Load => "session/load",
    }
}

/// A prompt part as its v1 content block (`agents-prompt-context`,
/// decision 6): `text`, a `resource_link`, a `resource` holding the text
/// as `text/plain`, or an `image` with its base64 data and MIME type
/// (`agents-prompt-images`, decision 5).
fn block(part: PromptPart<'_>) -> String {
    match part {
        PromptPart::Text(text) => format!(r#"{{"type":"text","text":{}}}"#, quote(text)),
        PromptPart::Link { uri, name } => format!(
            r#"{{"type":"resource_link","uri":{},"name":{}}}"#,
            quote(uri),
            quote(name)
        ),
        PromptPart::Embedded { uri, name: _, text } => format!(
            r#"{{"type":"resource","resource":{{"uri":{},"mimeType":"text/plain","text":{}}}}}"#,
            quote(uri),
            quote(text)
        ),
        PromptPart::Image { kind, data } => format!(
            r#"{{"type":"image","data":{},"mimeType":{}}}"#,
            quote(data),
            quote(kind.mime())
        ),
    }
}

/// An MCP server of a session request's `mcpServers`, run over stdio, which
/// every agent takes (`agents-mcp-server`, decision 2).
fn stdio_server(server: &McpServer) -> String {
    let args: Vec<String> = server.args.iter().map(|arg| quote(arg)).collect();
    let env: Vec<String> = server
        .env
        .iter()
        .map(|(name, value)| format!(r#"{{"name":{},"value":{}}}"#, quote(name), quote(value)))
        .collect();
    format!(
        r#"{{"name":{},"command":{},"args":[{}],"env":[{}]}}"#,
        quote(&server.name),
        quote(&server.command),
        args.join(","),
        env.join(",")
    )
}

/// A session request's `additionalDirectories` field, with its comma, or
/// nothing when there are none, so the line is as before.
fn additional(directories: &[String]) -> String {
    if directories.is_empty() {
        return String::new();
    }
    let quoted: Vec<String> = directories.iter().map(|dir| quote(dir)).collect();
    format!(r#","additionalDirectories":[{}]"#, quoted.join(","))
}

/// A session request's `_meta`, with its comma, or nothing when it would be
/// empty, so the line is as before. With the predictions off, it asks
/// claude-agent-acp not to predict the next prompt (`agents-air-extensions`,
/// decision 8). `instructions` go in Antigravity's own form, the one its
/// 1.6.4 obeyed in the live check (`agents-brindle-instructions`, decision
/// 1).
fn start_meta(suggestions: Suggestions, instructions: Option<&str>) -> String {
    let mut members = Vec::new();
    match suggestions {
        Suggestions::On => {}
        Suggestions::Off => members.push(r#""claudeCode":{"options":{"promptSuggestions":false}}"#.to_owned()),
    }
    if let Some(text) = instructions {
        members.push(format!(r#""antigravity":{{"systemPrompt":{{"append":{}}}}}"#, quote(text)));
    }
    if members.is_empty() {
        return String::new();
    }
    format!(r#","_meta":{{{}}}"#, members.join(","))
}

/// A request of the core's, by its id.
/// `session/list`'s `_meta` for an agent that serves AIR's index: a hundred
/// rows of `stage` (`agents-air-session-management`, decision 8). Brindle
/// never asks for `"all"` or `includeWorktrees`.
fn list_meta(stage: ListStage) -> &'static str {
    match stage {
        ListStage::Unarchived => r#","_meta":{"jetbrains":{"air":{"list":{"limit":100,"archived":"unarchived"}}}}"#,
        ListStage::Archived => r#","_meta":{"jetbrains":{"air":{"list":{"limit":100,"archived":"archived"}}}}"#,
    }
}

fn call(id: u64, method: &str, params: &str) -> Vec<u8> {
    line(format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":{},"params":{params}}}"#,
        quote(method)
    ))
}

/// `text` as a JSON string.
fn quote(text: &str) -> String {
    Value::from(text).to_string()
}

fn line(text: String) -> Vec<u8> {
    let mut bytes = text.into_bytes();
    bytes.push(b'\n');
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use brindle_remote_protocol::serde_json;
    use brindle_transcript::GoalAction;

    fn set(id: u64, session: &str, key: &OptionKey, value: &OptionValue) -> String {
        String::from_utf8(encode(Request::SetOption {
            id,
            session,
            key,
            value,
        }))
        .unwrap_or_default()
    }

    fn text(bytes: Vec<u8>) -> String {
        String::from_utf8(bytes).unwrap_or_default()
    }

    /// `agents-client-terminals` decision 8: each answer to a terminal
    /// request, in the schema's field names.
    #[test]
    fn terminal_answers_are_their_results_and_errors() {
        let id = Id::number(7);
        assert_eq!(
            text(encode(Request::TerminalCreated { id: &id, terminal: "brindle-1" })),
            "{\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{\"terminalId\":\"brindle-1\"}}\n"
        );
        assert_eq!(
            text(encode(Request::TerminalOutput {
                id: &id,
                output: "one\n\"two\"\n",
                truncated: false,
                exit: None,
            })),
            "{\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{\"output\":\"one\\n\\\"two\\\"\\n\",\"truncated\":false}}\n"
        );
        assert_eq!(
            text(encode(Request::TerminalOutput {
                id: &id,
                output: "",
                truncated: true,
                exit: Some(CommandExit { code: Some(3) }),
            })),
            "{\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{\"output\":\"\",\"truncated\":true,\
             \"exitStatus\":{\"exitCode\":3,\"signal\":null}}}\n"
        );
        assert_eq!(
            text(encode(Request::TerminalExit { id: &id, exit: CommandExit { code: None } })),
            "{\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{\"exitCode\":null,\"signal\":null}}\n"
        );
        // A Windows status as its unsigned value.
        assert_eq!(
            text(encode(Request::TerminalExit {
                id: &id,
                exit: CommandExit { code: Some(-1_073_741_819) },
            })),
            "{\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{\"exitCode\":3221225477,\"signal\":null}}\n"
        );
        let string = Id::parse(&serde_json::Value::from("t\"1")).unwrap_or_else(|| Id::number(0));
        assert_eq!(
            text(encode(Request::TerminalDone { id: &string })),
            "{\"jsonrpc\":\"2.0\",\"id\":\"t\\\"1\",\"result\":{}}\n"
        );
        for (refusal, code, message) in [
            (TerminalRefusal::BadParams("no command"), -32602, "Invalid params: no command"),
            (TerminalRefusal::Unknown, -32602, "Invalid params: unknown terminal"),
            (
                TerminalRefusal::TooMany,
                -32603,
                "an agent holds at most 8 terminals; release one first",
            ),
            (TerminalRefusal::Busy, -32603, "at most 16 terminal requests may wait at once"),
            (TerminalRefusal::StartFailed("cannot run x: not found"), -32603, "cannot run x: not found"),
            (TerminalRefusal::Released, -32603, "the terminal was released"),
            (
                TerminalRefusal::Restarted,
                -32603,
                "the terminal server restarted and ended the command",
            ),
        ] {
            let line = text(encode(Request::TerminalRefused { id: &id, refusal }));
            let value: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
            assert_eq!(value["id"], 7, "{line}");
            assert_eq!(value["error"]["code"], code, "{line}");
            assert_eq!(value["error"]["message"], message, "{line}");
            assert!(line.ends_with('\n') && line.matches('\n').count() == 1, "{line}");
        }
    }

    /// A prompt's parts in order (OpenSpec change `agents-prompt-context`,
    /// decision 6): text alone is the line from before, a link a
    /// `resource_link`, a kept text a `resource` of `text/plain`.
    #[test]
    fn a_prompts_parts_are_text_resource_links_and_resources_in_order() {
        let prompt = |parts: &[PromptPart<'_>]| {
            text(encode(Request::Prompt {
                id: 4,
                session: "s1",
                parts,
            }))
        };
        assert_eq!(
            prompt(&[PromptPart::Text("hi")]),
            "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"session/prompt\",\"params\":\
             {\"sessionId\":\"s1\",\"prompt\":[{\"type\":\"text\",\"text\":\"hi\"}]}}\n"
        );
        assert_eq!(
            prompt(&[
                PromptPart::Text("why?"),
                PromptPart::Embedded {
                    uri: "file:///c/1",
                    name: "cargo test",
                    text: "a\n\"b\"",
                },
                PromptPart::Link {
                    uri: "file:///home/u/a%20b.rs",
                    name: "a b.rs",
                },
            ]),
            "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"session/prompt\",\"params\":\
             {\"sessionId\":\"s1\",\"prompt\":[{\"type\":\"text\",\"text\":\"why?\"},\
             {\"type\":\"resource\",\"resource\":{\"uri\":\"file:///c/1\",\"mimeType\":\"text/plain\",\"text\":\"a\\n\\\"b\\\"\"}},\
             {\"type\":\"resource_link\",\"uri\":\"file:///home/u/a%20b.rs\",\"name\":\"a b.rs\"}]}}\n"
        );
        // Each part reads back as the schema's content block.
        let line = prompt(&[
            PromptPart::Text("t"),
            PromptPart::Embedded {
                uri: "file:///c/1",
                name: "n",
                text: "x",
            },
            PromptPart::Link {
                uri: "file:///a",
                name: "a",
            },
        ]);
        let value: serde_json::Value = serde_json::from_str(&line).unwrap();
        let request: agent_client_protocol_schema::v1::PromptRequest =
            serde_json::from_value(value["params"].clone()).unwrap();
        assert_eq!(request.prompt.len(), 3);
    }

    /// OpenSpec change `agents-prompt-ghost-text-send-now`, task 2.1: a
    /// message for the running turn carries a prompt's content blocks and
    /// the opt-in that keeps the agent from starting a turn, and Brindle
    /// writes each captured steer as the capture script did.
    #[test]
    fn a_steer_carries_a_prompts_blocks_and_is_written_as_captured() {
        let parts = [
            PromptPart::Text("a \"b\""),
            PromptPart::Image { kind: brindle_transcript::ImageType::Png, data: "iVBORw0K" },
            PromptPart::Link { uri: "file:///a", name: "a" },
        ];
        let line = text(encode(Request::Steer { id: 4, session: "s\"1", parts: &parts }));
        assert!(line.ends_with('\n') && line.matches('\n').count() == 1);
        let steer: serde_json::Value = serde_json::from_str(&line).unwrap();
        let prompt: serde_json::Value =
            serde_json::from_str(&text(encode(Request::Prompt { id: 4, session: "s\"1", parts: &parts }))).unwrap();
        assert_eq!(steer["method"], "_session/steering");
        assert_eq!(steer["params"]["sessionId"], "s\"1");
        assert_eq!(steer["params"]["prompt"], prompt["params"]["prompt"]);
        assert_eq!(steer["params"]["_meta"], serde_json::json!({"steering": {"idleBehavior": "promptRequired"}}));

        let mut checked = 0;
        for bytes in [
            &include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.119.2-steering.log")[..],
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.119.2-steering-permission.log"),
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.17.0-steering.log"),
            include_bytes!("../../../tests/fixtures/acp/copilot-1.0.129-steering.log"),
        ] {
            for line in std::str::from_utf8(bytes).unwrap_or_default().lines() {
                let Some(line) = line.strip_prefix("c>a\t").filter(|line| line.contains("_session/steering")) else {
                    continue;
                };
                let sent: serde_json::Value = serde_json::from_str(line).unwrap_or_default();
                let words = sent["params"]["prompt"][0]["text"].as_str().unwrap_or_default();
                let written = encode(Request::Steer {
                    id: sent["id"].as_u64().unwrap_or_default(),
                    session: sent["params"]["sessionId"].as_str().unwrap_or_default(),
                    parts: &[PromptPart::Text(words)],
                });
                assert_eq!(serde_json::from_slice::<serde_json::Value>(&written).unwrap_or_default(), sent);
                checked += 1;
            }
        }
        assert_eq!(checked, 6);
    }

    /// OpenSpec change `agents-prompt-images`, task 2.3: an image is v1's
    /// `image` content with its base64 data and its type's MIME type,
    /// pinned for each type, and reads back as the schema's image block.
    #[test]
    fn an_image_is_image_content_of_its_type() {
        use brindle_transcript::ImageType;
        for (kind, mime) in [
            (ImageType::Png, "image/png"),
            (ImageType::Jpeg, "image/jpeg"),
            (ImageType::Gif, "image/gif"),
            (ImageType::Webp, "image/webp"),
        ] {
            let line = text(encode(Request::Prompt {
                id: 4,
                session: "s1",
                parts: &[PromptPart::Text("what is wrong here?"), PromptPart::Image { kind, data: "iVBORw0K" }],
            }));
            assert_eq!(
                line,
                format!(
                    "{{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"session/prompt\",\"params\":\
                     {{\"sessionId\":\"s1\",\"prompt\":[{{\"type\":\"text\",\"text\":\"what is wrong here?\"}},\
                     {{\"type\":\"image\",\"data\":\"iVBORw0K\",\"mimeType\":\"{mime}\"}}]}}}}\n"
                )
            );
            let value: serde_json::Value = serde_json::from_str(&line).unwrap();
            let request: agent_client_protocol_schema::v1::PromptRequest =
                serde_json::from_value(value["params"].clone()).unwrap();
            match &request.prompt[1] {
                agent_client_protocol_schema::v1::ContentBlock::Image(image) => {
                    assert_eq!((image.data.as_str(), image.mime_type.as_str()), ("iVBORw0K", mime));
                }
                other => panic!("not an image block: {other:?}"),
            }
        }
    }

    /// `additionalDirectories` is written only when there are some, so a
    /// session's start is the line from before for every other agent.
    #[test]
    fn session_requests_name_more_directories_only_when_given() {
        let dirs = ["/home/u/.cache/brindle/attachments/s1".to_owned()];
        assert_eq!(
            text(encode(Request::NewSession {
                id: 2,
                cwd: "/w",
                directories: &dirs,
                suggestions: Suggestions::On,
                server: None,
                instructions: None,
            })),
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"session/new\",\"params\":\
             {\"cwd\":\"/w\",\"additionalDirectories\":[\"/home/u/.cache/brindle/attachments/s1\"],\"mcpServers\":[]}}\n"
        );
        assert_eq!(
            text(encode(Request::NewSession {
                id: 2,
                cwd: "/w",
                directories: &[],
                suggestions: Suggestions::On,
                server: None,
                instructions: None,
            })),
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"session/new\",\"params\":\
             {\"cwd\":\"/w\",\"mcpServers\":[]}}\n"
        );
        assert_eq!(
            text(encode(Request::Continue {
                id: 3,
                how: Continued::Resume,
                session: "s1",
                cwd: "/w",
                directories: &dirs,
                suggestions: Suggestions::On,
                server: None,
                instructions: None,
            })),
            "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"session/resume\",\"params\":\
             {\"sessionId\":\"s1\",\"cwd\":\"/w\",\"additionalDirectories\":[\"/home/u/.cache/brindle/attachments/s1\"],\"mcpServers\":[]}}\n"
        );
        for line in [
            encode(Request::NewSession {
                id: 2,
                cwd: "/w",
                directories: &dirs,
                suggestions: Suggestions::On,
                server: None,
                instructions: None,
            }),
            encode(Request::Continue {
                id: 3,
                how: Continued::Load,
                session: "s1",
                cwd: "/w",
                directories: &dirs,
                suggestions: Suggestions::On,
                server: None,
                instructions: None,
            }),
        ] {
            let value: serde_json::Value = serde_json::from_slice(&line).unwrap();
            assert_eq!(value["params"]["additionalDirectories"][0], dirs[0].as_str());
        }
    }

    /// Brindle's own MCP server, in ACP's stdio form (`agents-mcp-server`,
    /// decision 3), its values quoted whatever they hold.
    #[test]
    fn session_requests_name_brindles_server_when_it_is_given() {
        let server = McpServer {
            name: "brindle-3f9c2a1b".into(),
            command: "C:\\Users\\u \"x\"\\brindle-remote.exe".into(),
            args: vec!["mcp".into()],
            env: vec![("BRINDLE_TOOLS_ENDPOINT".into(), "\\\\.\\pipe\\b\n".into()), ("BRINDLE_TOOLS_TOKEN".into(), "00ff".into())],
        };
        let servers = "\"mcpServers\":[{\"name\":\"brindle-3f9c2a1b\",\
             \"command\":\"C:\\\\Users\\\\u \\\"x\\\"\\\\brindle-remote.exe\",\"args\":[\"mcp\"],\"env\":[\
             {\"name\":\"BRINDLE_TOOLS_ENDPOINT\",\"value\":\"\\\\\\\\.\\\\pipe\\\\b\\n\"},\
             {\"name\":\"BRINDLE_TOOLS_TOKEN\",\"value\":\"00ff\"}]}]";
        assert_eq!(
            text(encode(Request::NewSession {
                id: 2,
                cwd: "/w",
                directories: &[],
                suggestions: Suggestions::On,
                server: Some(&server),
                instructions: None,
            })),
            format!("{{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"session/new\",\"params\":{{\"cwd\":\"/w\",{servers}}}}}\n")
        );
        for (how, method) in [(Continued::Resume, "session/resume"), (Continued::Load, "session/load")] {
            assert_eq!(
                text(encode(Request::Continue {
                    id: 3,
                    how,
                    session: "s1",
                    cwd: "/w",
                    directories: &[],
                    suggestions: Suggestions::On,
                    server: Some(&server),
                    instructions: None,
                })),
                format!(
                    "{{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"{method}\",\"params\":\
                     {{\"sessionId\":\"s1\",\"cwd\":\"/w\",{servers}}}}}\n"
                )
            );
        }
    }

    /// With the predictions off (`agents-air-extensions`, decision 8), each
    /// start asks claude-agent-acp not to make them; on, the line is as
    /// before.
    #[test]
    fn session_requests_turn_the_predicted_prompt_off_when_asked() {
        assert_eq!(
            text(encode(Request::NewSession {
                id: 2,
                cwd: "/w",
                directories: &[],
                suggestions: Suggestions::Off,
                server: None,
                instructions: None,
            })),
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"session/new\",\"params\":\
             {\"cwd\":\"/w\",\"mcpServers\":[],\"_meta\":{\"claudeCode\":{\"options\":{\"promptSuggestions\":false}}}}}\n"
        );
        for how in [Continued::Resume, Continued::Load] {
            let line = encode(Request::Continue {
                id: 3,
                how,
                session: "s1",
                cwd: "/w",
                directories: &[],
                suggestions: Suggestions::Off,
                server: None,
                instructions: None,
            });
            let value: serde_json::Value = serde_json::from_slice(&line).unwrap();
            assert_eq!(value["params"]["_meta"]["claudeCode"]["options"]["promptSuggestions"], false);
            assert_eq!(value["params"]["sessionId"], "s1");
        }
    }

    /// `agents-brindle-instructions`, decision 1: the text in Antigravity's
    /// form, beside whatever else the request's `_meta` holds.
    #[test]
    fn session_requests_append_instructions_beside_the_rest_of_the_meta() {
        let text = "One.\n- \"Two\"";
        let appended = serde_json::json!({"systemPrompt": {"append": text}});
        for (suggestions, meta) in [
            (Suggestions::On, serde_json::json!({"antigravity": appended})),
            (
                Suggestions::Off,
                serde_json::json!({"claudeCode": {"options": {"promptSuggestions": false}}, "antigravity": appended}),
            ),
        ] {
            let new = Request::NewSession {
                id: 2,
                cwd: "/w",
                directories: &[],
                suggestions,
                server: None,
                instructions: Some(text),
            };
            let again = |how| Request::Continue {
                id: 3,
                how,
                session: "s1",
                cwd: "/w",
                directories: &[],
                suggestions,
                server: None,
                instructions: Some(text),
            };
            for request in [new, again(Continued::Resume), again(Continued::Load)] {
                let value: serde_json::Value = serde_json::from_slice(&encode(request)).unwrap();
                assert_eq!(value["params"]["_meta"], meta, "{request:?}");
                assert_eq!(value["params"]["mcpServers"], serde_json::json!([]));
            }
        }
    }

    /// The modes' and the model list's sets (OpenSpec change
    /// `agents-commands`); the config options' are pinned in `rpc.rs`.
    #[test]
    fn a_modes_set_is_set_mode_and_a_models_set_model() {
        let plan = OptionValue::Choice {
            value: "plan".into(),
        };
        assert_eq!(
            set(11, "s1", &OptionKey::Modes, &plan),
            "{\"jsonrpc\":\"2.0\",\"id\":11,\"method\":\"session/set_mode\",\"params\":\
             {\"sessionId\":\"s1\",\"modeId\":\"plan\"}}\n"
        );
        let model = OptionValue::Choice {
            value: "sonnet \"x\"".into(),
        };
        assert_eq!(
            set(12, "s1", &OptionKey::Models, &model),
            "{\"jsonrpc\":\"2.0\",\"id\":12,\"method\":\"session/set_model\",\"params\":\
             {\"sessionId\":\"s1\",\"modelId\":\"sonnet \\\"x\\\"\"}}\n"
        );
    }

    /// The captured `session/set_mode` and `session/set_model` lines (Codex
    /// 2.12, Antigravity 1.5.16, claude-code-acp 0.16.2's `set_mode`, and
    /// its `set_model` of a listed and an unlisted model) are the ones
    /// Brindle writes.
    #[test]
    fn the_captured_sets_are_written_as_brindle_writes_them() {
        let captures = [
            include_str!("../../../tests/fixtures/acp/codex-acp-2.12.0-list.log"),
            include_str!("../../../tests/fixtures/acp/antigravity-1.5.16-reject.log"),
            include_str!("../../../tests/fixtures/acp/claude-code-acp-0.16.2-reject.log"),
            include_str!("../../../tests/fixtures/acp/claude-code-acp-0.16.2-set-model.log"),
            include_str!("../../../tests/fixtures/acp/claude-code-acp-0.16.2-set-model-unlisted.log"),
        ];
        let mut seen = Vec::new();
        for capture in captures {
            let sets = capture
                .lines()
                .filter_map(|line| line.strip_prefix("c>a\t"))
                .map(|line| serde_json::from_str::<Value>(line).unwrap_or_else(|e| panic!("{e}")))
                .filter(|line| {
                    line["method"] == "session/set_mode" || line["method"] == "session/set_model"
                });
            for sent in sets {
                let method = sent["method"].as_str().unwrap_or_default().to_owned();
                let params = &sent["params"];
                let (key, field) = if method == "session/set_mode" {
                    (OptionKey::Modes, "modeId")
                } else {
                    (OptionKey::Models, "modelId")
                };
                let value = OptionValue::Choice {
                    value: params[field].as_str().unwrap_or_else(|| panic!("{method}")).into(),
                };
                let id = sent["id"].as_u64().unwrap_or_else(|| panic!("{method}"));
                let session = params["sessionId"].as_str().unwrap_or_else(|| panic!("{method}"));
                let ours: Value = serde_json::from_str(&set(id, session, &key, &value))
                    .unwrap_or_else(|e| panic!("{e}"));
                assert_eq!(ours, sent, "{method}");
                seen.push(method);
            }
        }
        assert!(seen.iter().any(|method| method == "session/set_mode"), "{seen:?}");
        assert!(seen.iter().any(|method| method == "session/set_model"), "{seen:?}");
    }

    /// `agents-form-elicitation`: an accept carries the values as plain
    /// JSON by key, numbers as sent; a decline and a cancel carry none;
    /// the two refusals are `-32602`, each with its own message.
    #[test]
    fn an_elicitation_answer_is_its_action_with_the_values_as_plain_json() {
        use std::collections::BTreeMap;

        use brindle_transcript::FormValue;

        use crate::acp::forms::Refusal;

        let id = Id::number(7);
        let number = |text: &str| serde_json::from_str(text).unwrap_or_else(|_| serde_json::Number::from(0));
        let values = BTreeMap::from([
            ("email".to_owned(), FormValue::Text("ada@example.com".into())),
            ("ratio".to_owned(), FormValue::Number(number("0.50"))),
            ("workers".to_owned(), FormValue::Integer(4)),
            ("tests".to_owned(), FormValue::Boolean(true)),
            ("question_1".to_owned(), FormValue::Many(vec!["billing".into(), "auth".into()])),
        ]);
        assert_eq!(
            text(encode(Request::ElicitationAnswer { id: &id, answer: Answer::Accept(&values) })),
            "{\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{\"action\":\"accept\",\"content\":\
             {\"email\":\"ada@example.com\",\"question_1\":[\"billing\",\"auth\"],\"ratio\":0.5,\
             \"tests\":true,\"workers\":4}}}\n"
        );
        let empty = BTreeMap::new();
        assert_eq!(
            text(encode(Request::ElicitationAnswer { id: &id, answer: Answer::Accept(&empty) })),
            "{\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{\"action\":\"accept\",\"content\":{}}}\n"
        );
        let string = Id::parse(&serde_json::Value::from("q\"1")).unwrap_or_else(|| Id::number(0));
        assert_eq!(
            text(encode(Request::ElicitationAnswer { id: &string, answer: Answer::Decline })),
            "{\"jsonrpc\":\"2.0\",\"id\":\"q\\\"1\",\"result\":{\"action\":\"decline\"}}\n"
        );
        assert_eq!(
            text(encode(Request::ElicitationAnswer { id: &id, answer: Answer::Cancel })),
            "{\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{\"action\":\"cancel\"}}\n"
        );
        assert_eq!(
            text(encode(Request::Error { id: Some(&id), refusal: Refusal::FormOnly })),
            "{\"jsonrpc\":\"2.0\",\"id\":7,\"error\":{\"code\":-32602,\
             \"message\":\"Brindle offers form elicitation only\"}}\n"
        );
        assert_eq!(
            text(encode(Request::Error { id: Some(&id), refusal: Refusal::InvalidParams })),
            "{\"jsonrpc\":\"2.0\",\"id\":7,\"error\":{\"code\":-32602,\"message\":\"Invalid params\"}}\n"
        );
        // `agents-bounds-no-silent-loss` task 1.5: a terminal request over
        // `MAX_LINE`.
        assert_eq!(
            text(encode(Request::Error { id: Some(&id), refusal: Refusal::TooLarge })),
            "{\"jsonrpc\":\"2.0\",\"id\":7,\"error\":{\"code\":-32600,\
             \"message\":\"the request was over the 8 MiB limit\"}}\n"
        );
    }

    /// `agents-air-background-work` task 2.4: a stop and each goal action,
    /// line for line, in the captures' field names and order.
    #[test]
    fn the_background_work_requests_are_written_as_designed() {
        assert_eq!(
            text(encode(Request::StopTask { id: 7, session: "s\"1", task: "b4mlkzt61" })),
            "{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"_session/async_task/stop\",\
             \"params\":{\"sessionId\":\"s\\\"1\",\"asyncTaskId\":\"b4mlkzt61\"}}\n"
        );
        for (action, name) in [(GoalAction::Pause, "pause"), (GoalAction::Resume, "resume"), (GoalAction::Clear, "clear")] {
            assert_eq!(
                text(encode(Request::Goal { id: 9, session: "s1", action })),
                format!("{{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"_session/goal\",\"params\":{{\"sessionId\":\"s1\",\"action\":\"{name}\"}}}}\n")
            );
        }
    }

    /// The captured stops and goal actions (B2, B9, B10, B12) parse as the
    /// lines Brindle writes for them do.
    #[test]
    fn the_captured_background_requests_are_written_as_brindle_writes_them() {
        let value = |bytes: Vec<u8>| serde_json::from_slice::<serde_json::Value>(&bytes).unwrap_or_default();
        let mut checked = (0, 0);
        for bytes in [
            &include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-bg-stop.log")[..],
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-bg-terminal.log"),
            include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-air-goal.log"),
            include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-goal-codex.log"),
        ] {
            for line in std::str::from_utf8(bytes).unwrap_or_default().lines() {
                let Some(line) = line.strip_prefix("c>a\t") else {
                    continue;
                };
                let sent: serde_json::Value = serde_json::from_str(line).unwrap_or_default();
                let id = sent["id"].as_u64().unwrap_or_default();
                let str = |key: &str| sent["params"][key].as_str().unwrap_or_default();
                let written = match sent["method"].as_str() {
                    Some("_session/async_task/stop") => {
                        checked.0 += 1;
                        value(encode(Request::StopTask { id, session: str("sessionId"), task: str("asyncTaskId") }))
                    }
                    // `set` is the `/goal` prompt, never sent this way.
                    Some("_session/goal") => match GoalAction::named(str("action")) {
                        Some(action) => {
                            checked.1 += 1;
                            value(encode(Request::Goal { id, session: str("sessionId"), action }))
                        }
                        None => continue,
                    },
                    _ => continue,
                };
                assert_eq!(written, sent);
            }
        }
        assert!(checked.0 >= 2 && checked.1 >= 4, "{checked:?}");
    }

    /// `agents-air-session-management` task 2.4: each request, line for
    /// line, in the captures' field names and order; a whole fork leaves
    /// `cursorId` out; a list carries the index's `_meta` only when asked,
    /// before its cursor.
    #[test]
    fn the_session_management_requests_are_written_as_designed() {
        assert_eq!(
            text(encode(Request::Rewind { id: 6, session: "s\"1", cursor: "before:u1" })),
            "{\"jsonrpc\":\"2.0\",\"id\":6,\"method\":\"_session/rewind\",\
             \"params\":{\"sessionId\":\"s\\\"1\",\"cursorId\":\"before:u1\"}}\n"
        );
        assert_eq!(
            text(encode(Request::Fork { id: 8, session: "s1", cwd: r"C:\w", cursor: Some("before:u2") })),
            "{\"jsonrpc\":\"2.0\",\"id\":8,\"method\":\"session/fork\",\
             \"params\":{\"sessionId\":\"s1\",\"cwd\":\"C:\\\\w\",\"mcpServers\":[],\"cursorId\":\"before:u2\"}}\n"
        );
        assert_eq!(
            text(encode(Request::Fork { id: 6, session: "s1", cwd: "/w", cursor: None })),
            "{\"jsonrpc\":\"2.0\",\"id\":6,\"method\":\"session/fork\",\
             \"params\":{\"sessionId\":\"s1\",\"cwd\":\"/w\",\"mcpServers\":[]}}\n"
        );
        assert_eq!(
            text(encode(Request::Archive { id: 6, session: "s1", archived: true })),
            "{\"jsonrpc\":\"2.0\",\"id\":6,\"method\":\"_session/archive\",\"params\":{\"sessionId\":\"s1\"}}\n"
        );
        assert_eq!(
            text(encode(Request::Archive { id: 9, session: "s1", archived: false })),
            "{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"_session/unarchive\",\"params\":{\"sessionId\":\"s1\"}}\n"
        );
        assert_eq!(
            text(encode(Request::Rename { id: 5, session: "s1", title: "Renamed \u{e9}\n" })),
            "{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"_session/rename\",\
             \"params\":{\"sessionId\":\"s1\",\"title\":\"Renamed \u{e9}\\n\"}}\n"
        );
        let list = |cursor, index| text(encode(Request::List { id: 4, cwd: "/w", cursor, index }));
        assert_eq!(
            list(None, Some(ListStage::Unarchived)),
            "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"session/list\",\"params\":{\"cwd\":\"/w\",\
             \"_meta\":{\"jetbrains\":{\"air\":{\"list\":{\"limit\":100,\"archived\":\"unarchived\"}}}}}}\n"
        );
        assert_eq!(
            list(Some("air-list:2"), Some(ListStage::Archived)),
            "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"session/list\",\"params\":{\"cwd\":\"/w\",\
             \"_meta\":{\"jetbrains\":{\"air\":{\"list\":{\"limit\":100,\"archived\":\"archived\"}}}},\
             \"cursor\":\"air-list:2\"}}\n"
        );
        assert_eq!(
            list(None, None),
            "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"session/list\",\"params\":{\"cwd\":\"/w\"}}\n"
        );
    }

    /// The captured rewinds, forks, archives, unarchives and renames of R2,
    /// R3 and R4 parse as the lines Brindle writes for them do, but for
    /// Antigravity's `"cursorId": null`, which Brindle leaves out. (R4's
    /// lists asked for pages of 2, and named no stage for the unarchived
    /// ones, so the list lines are pinned by hand above.)
    #[test]
    fn the_captured_session_management_requests_are_written_as_brindle_writes_them() {
        use crate::acp::v1::decode::tests::{INDEX_CAPTURES, SESSION_CAPTURES};
        let value = |bytes: Vec<u8>| serde_json::from_slice::<serde_json::Value>(&bytes).unwrap_or_default();
        let mut checked = 0;
        for (name, bytes) in SESSION_CAPTURES.iter().chain(INDEX_CAPTURES.iter()) {
            for line in std::str::from_utf8(bytes).unwrap_or_default().lines() {
                let Some(line) = line.strip_prefix("c>a\t") else {
                    continue;
                };
                let sent: serde_json::Value = serde_json::from_str(line).unwrap_or_default();
                let id = sent["id"].as_u64().unwrap_or_default();
                let params = &sent["params"];
                let str = |key: &str| params[key].as_str().unwrap_or_default();
                let written = match sent["method"].as_str() {
                    Some("_session/rewind") => {
                        value(encode(Request::Rewind { id, session: str("sessionId"), cursor: str("cursorId") }))
                    }
                    Some("session/fork") => value(encode(Request::Fork {
                        id,
                        session: str("sessionId"),
                        cwd: str("cwd"),
                        cursor: params["cursorId"].as_str(),
                    })),
                    Some(method @ ("_session/archive" | "_session/unarchive")) => value(encode(Request::Archive {
                        id,
                        session: str("sessionId"),
                        archived: method == "_session/archive",
                    })),
                    Some("_session/rename") => {
                        value(encode(Request::Rename { id, session: str("sessionId"), title: str("title") }))
                    }
                    _ => continue,
                };
                let mut sent = sent.clone();
                if sent["params"]["cursorId"].is_null()
                    && let Some(params) = sent["params"].as_object_mut()
                {
                    params.remove("cursorId");
                }
                assert_eq!(written, sent, "{name}");
                checked += 1;
            }
        }
        assert!(checked >= 25, "{checked}");
    }

    /// `agents-air-session-management` task 2.1: the declaration's two
    /// constants, byte for byte, are the ones the captures R1 to R6 sent
    /// (with `agents-air-codex`'s `planContentDelta` beside them), and the
    /// line carries both; `agents-air-background-work` task 3.2 adds the
    /// subagent sessions the captures B3 to B11 declared.
    #[test]
    fn the_declaration_offers_cursors_and_declares_the_index_and_rewind() {
        assert_eq!(
            AIR,
            r#""_meta":{"jetbrains":{"air":{"version":1,"capabilities":["diffPatch","sessionFailure","recommendedValue","loadReplayEnd","planContentDelta","sessionIndex","sessionRewind","asyncTasks","nativeSubagentSessions","backgroundSubagents"]}}}"#
        );
        assert_eq!(
            SESSION,
            r#""session":{"configOptions":{"boolean":{}},"compaction":{},"promptSuggestions":{},"cursors":{},"notices":{}}"#
        );
        let line = text(encode(Request::Initialize { id: 1, version: "0.3.0", terminals: false }));
        assert!(line.contains(AIR) && line.contains(SESSION), "{line}");
        let value: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
        let offered = &value["params"]["clientCapabilities"];
        assert_eq!(offered["session"]["cursors"], serde_json::json!({}));
        assert_eq!(offered["session"]["notices"], serde_json::json!({}));
        assert_eq!(
            offered["_meta"]["jetbrains"]["air"]["capabilities"],
            serde_json::json!([
                "diffPatch",
                "sessionFailure",
                "recommendedValue",
                "loadReplayEnd",
                "planContentDelta",
                "sessionIndex",
                "sessionRewind",
                "asyncTasks",
                "nativeSubagentSessions",
                "backgroundSubagents"
            ])
        );
    }

    /// The AIR declaration holds exactly the capabilities each change's
    /// design decision names, no more and no fewer, so one left out of the
    /// constant fails here: `agents-air-extensions` decision 1,
    /// `agents-air-codex` decision 1, `agents-air-session-management`
    /// decision 1, and `agents-air-background-work` decision 1. An agent
    /// sends a capability's records only when the client declares it, so a
    /// missing one is silent (without `asyncTasks`, a backgrounded command
    /// never became a task against claude-agent-acp 0.117.1).
    #[test]
    fn the_declaration_holds_every_capability_the_designs_name() {
        let designs: [(&str, &[&str]); 4] = [
            ("agents-air-extensions", &["diffPatch", "sessionFailure", "recommendedValue", "loadReplayEnd"]),
            ("agents-air-codex", &["planContentDelta"]),
            ("agents-air-session-management", &["sessionIndex", "sessionRewind"]),
            ("agents-air-background-work", &["asyncTasks", "nativeSubagentSessions", "backgroundSubagents"]),
        ];
        let value: serde_json::Value = serde_json::from_str(&format!("{{{AIR}}}")).unwrap_or_default();
        let declared: Vec<&str> = value["_meta"]["jetbrains"]["air"]["capabilities"]
            .as_array()
            .map(|names| names.iter().filter_map(serde_json::Value::as_str).collect())
            .unwrap_or_default();
        for (change, names) in designs {
            for name in names {
                assert!(declared.contains(name), "{change} declares {name}: {declared:?}");
            }
        }
        let named: Vec<&str> = designs.iter().flat_map(|(_, names)| names.iter().copied()).collect();
        assert_eq!(declared, named, "only the designs' capabilities, in their order");
    }
}
