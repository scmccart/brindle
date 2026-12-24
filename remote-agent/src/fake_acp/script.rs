//! The fake ACP agent's script (design decision 16 of the OpenSpec change
//! `agents-sessions`): what `brindle-fake-acp-agent` reads, writes and does,
//! one step per line, so a test plays an agent without a real one.
//!
//! ```text
//! # A comment; blank lines are skipped too.
//! record /tmp/case/received.jsonl
//! expect initialize
//! respond {"protocolVersion":1,"agentInfo":{"name":"fake","version":"1.0"}}
//! expect session/new
//! respond-error -32000 "run fake login"
//! stderr fake: no login
//! wait-file /tmp/case/go
//! send {"jsonrpc":"2.0","method":"session/update","params":{}}
//! send-raw hello world
//! exit 1
//! ```
//!
//! - `record <path>`: each message a later `expect` matches is appended to
//!   this file, as the line it came in, so the test reads what the agent
//!   was sent.
//! - `record-all <path>`: from then on, every message read from stdin is
//!   appended to this file, the ones an `expect` skips included, so a test
//!   counts what the agent was sent however the steps after it matched
//!   (OpenSpec change `agents-process-lifecycle`: an answer written twice).
//! - `record-prompts <path>`: each `session/prompt` or `_session/steering`
//!   a later `expect` matches is summed up in this file, one JSON line
//!   each: each
//!   content block's type and size, an image's MIME type and the hash of
//!   its decoded bytes, a resource's hash, a link's URI
//!   ([`prompt_summary`], OpenSpec change `agents-prompt-images`), so a
//!   test checks a large prompt without the agent recording all of it.
//! - `expect <method>`: read lines from stdin until a message with that
//!   method comes (lines before it are skipped).
//! - `expect-in <session> <method>`: read until a message with that method
//!   naming ACP session `session` in its `params.sessionId` comes (OpenSpec
//!   change `agents-shared-process`: one agent process serving several
//!   zones). The lines it skips are kept, and every later `expect`,
//!   `expect-in` or `expect-response` looks through them first, oldest
//!   first, before reading on; so a script serves two sessions whose lines
//!   interleave in any order.
//! - `expect-response <id>`: read lines from stdin until the response to
//!   the agent's own request `id` (a JSON value: `"p1"`, `7`) comes, and
//!   record it as `expect` does, so a test reads what the agent was
//!   answered (lines before it are skipped).
//! - `send <json>`: write one JSON value as a line to stdout, exactly as
//!   written.
//! - `send-raw <text>`: write the text as a line, whatever it is (lines
//!   that aren't JSON, unknown variants).
//! - `send-part <text>`: write the text with no line end and flush, so a
//!   run of them and a `send-raw` after make one long line arriving in
//!   pieces (OpenSpec change `agents-checkpoint-deltas`). The text is
//!   trimmed, as every step's argument is, so a piece neither starts nor
//!   ends with a space.
//! - `respond <json>`: answer the last request an `expect` matched with
//!   that `result`; a notification matched since (`session/cancel`)
//!   doesn't change which.
//! - `respond-error <code> <message> [<data>]`: answer it with an error;
//!   the message is one word, or a JSON string for one with spaces, and the
//!   optional JSON after it is the error's `data` (a `-32022`'s
//!   `{ requested, supported }`).
//! - `respond-in <session> <json>`: answer the last request an `expect-in`
//!   of `session` matched with that `result`, whichever request any
//!   `expect` matched since.
//! - `respond-to <id> <json>`: answer the agent's earlier request `id` (a
//!   JSON value: `3`, `"p1"`) with that `result`, whichever request an
//!   `expect` matched last (OpenSpec change `agents-login`: a late answer
//!   to an `authenticate` the client cancelled).
//! - `respond-error-to <id> <code> <message> [<data>]`: answer request
//!   `id` with an error, its arguments after the id as `respond-error`'s.
//! - `stderr <text>`: write the text as a line to stderr.
//! - `pace <ms>`: from then on, each `send`, `send-raw` or `send-part`
//!   waits until `ms` milliseconds after the previous one was written, so
//!   a reply trickles in as a real agent's does (OpenSpec change
//!   `agents-absorb-cost`, decision 5); `pace 0` turns it off. For the
//!   perf suite, which asserts nothing: a test that asserts gates on files.
//! - `wait-file <path>`: wait until the file exists, a gate the test
//!   creates (never a sleep).
//! - `record-env <path>`: write the agent's environment to the file, one
//!   `KEY=value` line per variable, sorted by name ([`env_text`]).
//! - `mcp-start`: start that server and initialize it at once, as an agent
//!   does when it opens a conversation, so Brindle knows it is there
//!   before the agent asks permission to use it.
//! - `mcp-call <tool> [<json>]`: call `tool` of the MCP server the last
//!   `session/new`, `session/load` or `session/resume` an `expect` matched
//!   gave the agent (its command, arguments and variables, as the agent
//!   starts it), with the JSON object as its arguments, and wait for the
//!   answer. The agent starts the server on its first call, and again when
//!   a later conversation names another. It is the agent's, as a real one
//!   uses it: the script's own `send` steps tell Brindle about the call.
//!   An agent that names itself `claude-agent-acp` in its `initialize`
//!   (`agentInfo.name`) is the one Brindle gives its server, and lets the
//!   call be allowed by Brindle (OpenSpec change `agents-mcp-server`).
//! - A `send` writes `<mcp-server>` as the name that conversation gave the
//!   MCP server ([`with_server`]), for the tool name `mcp__NAME__TOOL` a
//!   call of it is told by.
//! - `record-mcp <path>`: each later `mcp-call`'s answer is appended to
//!   this file, one JSON line each.
//! - `exit <code>`: exit with that status.
//! - `once <path>` … `again`: on the script's first run (no file at
//!   `path`) the agent creates the file and plays the steps up to `again`,
//!   then idles; on a later run (an agent started again with the same
//!   script, the file there) it skips to the steps after `again` (OpenSpec
//!   change `agents-clear-rename`: a restart that refuses `initialize`).
//! - `args <word…>`: the steps after it, up to the next `args`, are a
//!   section played when the agent's arguments after the script are
//!   exactly those words; the steps before the first `args` are played
//!   when there are none ([`Script::steps_for`]). A terminal login runs
//!   the agent's command with the login method's arguments, so one script
//!   plays both the agent and its login program.
//!
//! [`parse`] reads a script whole, or says which line is wrong and why,
//! and never panics; [`Received::parse`], [`result_line`] and
//! [`error_line`] are what the player reads and writes. A whole pure module
//! (`fcis` R2, R3; `PURE_MODULES`): the binary's `main` does the IO.

use std::fmt;
use std::time::Duration;

use brindle_remote_protocol::serde_json::{self, Map, Value, json};

/// One step of a script.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Record {
        path: String,
    },
    /// Every message read from then on goes to `path`.
    RecordAll {
        path: String,
    },
    /// Each `session/prompt` a later `expect` matches is summed up in
    /// `path` ([`prompt_summary`]).
    RecordPrompts {
        path: String,
    },
    Expect {
        method: String,
    },
    /// A message with `method` naming ACP session `session`; the lines read
    /// before it are kept for later expects.
    ExpectIn {
        session: String,
        method: String,
    },
    /// The answer to the last request an `expect-in` of `session` matched.
    RespondIn {
        session: String,
        result: Value,
    },
    /// The response to the agent's request `id`.
    ExpectResponse {
        id: Value,
    },
    /// `line` is the JSON as written, checked to be one value.
    Send {
        line: String,
    },
    SendRaw {
        text: String,
    },
    /// Written with no line end, so pieces make one long line.
    SendPart {
        text: String,
    },
    Respond {
        result: Value,
    },
    RespondError {
        code: i64,
        message: String,
        data: Option<Value>,
    },
    /// The answer to the agent's earlier request `id`.
    RespondTo {
        id: Value,
        result: Value,
    },
    /// An error answering the agent's earlier request `id`.
    RespondErrorTo {
        id: Value,
        code: i64,
        message: String,
        data: Option<Value>,
    },
    Stderr {
        text: String,
    },
    WaitFile {
        path: String,
    },
    /// Each later write waits until `every` after the previous one; zero
    /// turns it off.
    Pace {
        every: Duration,
    },
    RecordEnv {
        path: String,
    },
    /// Each later `mcp-call`'s answer is appended to `path`, one JSON line.
    RecordMcp {
        path: String,
    },
    /// Starts the MCP server the agent was last given and initializes it,
    /// as an agent does when it opens a conversation; an `mcp-call` that
    /// comes first starts it as late as that.
    McpStart,
    /// Calls `tool` of the MCP server the agent was last given in a
    /// `session/new`, `session/load` or `session/resume`, with `arguments`,
    /// and waits for its answer (OpenSpec change `agents-mcp-server`).
    McpCall {
        tool: String,
        arguments: Value,
    },
    Exit {
        code: i32,
    },
    /// The first run of the script (no file at `path`) creates the file
    /// and plays on up to [`Step::Again`]; a later run, the file there,
    /// skips to the steps after it (OpenSpec change `agents-clear-rename`:
    /// an agent started again plays another part).
    Once {
        path: String,
    },
    /// Where a first run ends, and a later run's steps begin.
    Again,
}

/// A parsed script: its sections, the first one (played with no
/// arguments) always there, maybe empty.
#[derive(Debug, Clone, PartialEq)]
pub struct Script {
    sections: Vec<Section>,
}

/// The steps played when the agent's arguments after the script are
/// exactly `args`.
#[derive(Debug, Clone, PartialEq)]
struct Section {
    args: Vec<String>,
    steps: Vec<Step>,
}

impl Script {
    /// The steps to play for the agent's arguments after the script, or
    /// `None` when no section is for them.
    pub fn steps_for(&self, args: &[String]) -> Option<&[Step]> {
        self.sections
            .iter()
            .find(|section| section.args == args)
            .map(|section| section.steps.as_slice())
    }
}

/// What is wrong with a script's line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// A word that isn't a step.
    UnknownStep { word: String },
    /// A step without the argument it needs.
    Missing {
        step: &'static str,
        what: &'static str,
    },
    /// An argument that isn't the JSON it must be.
    BadJson { step: &'static str, error: String },
    /// A count of milliseconds that isn't a whole, non-negative number.
    BadMillis { step: &'static str, text: String },
    /// A code that isn't an integer of its range.
    BadCode { step: &'static str, text: String },
    /// A `respond` or `respond-error` before any `expect` of its section:
    /// there is no request to answer.
    NoRequest { step: &'static str },
    /// A `respond-in` before any `expect-in` of its session in its section.
    NoRequestIn { session: String },
    /// A second `args` section for the same words.
    RepeatedSection { words: Vec<String> },
}

/// A script that doesn't parse: the line (from 1) and its problem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadScript {
    pub line: usize,
    pub problem: Problem,
}

impl fmt::Display for BadScript {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: ", self.line)?;
        match &self.problem {
            Problem::UnknownStep { word } => write!(f, "{word:?} isn't a step"),
            Problem::Missing { step, what } => write!(f, "{step} needs {what}"),
            Problem::BadJson { step, error } => write!(f, "{step}'s JSON doesn't parse: {error}"),
            Problem::BadMillis { step, text } => {
                write!(f, "{step}'s {text:?} isn't a whole number of milliseconds")
            }
            Problem::BadCode { step, text } => write!(f, "{step}'s code {text:?} isn't a number"),
            Problem::NoRequest { step } => {
                write!(
                    f,
                    "{step} comes before any expect, so there is no request to answer"
                )
            }
            Problem::NoRequestIn { session } => write!(
                f,
                "respond-in {session} comes before any expect-in {session}, so there is no request to answer"
            ),
            Problem::RepeatedSection { words } => {
                write!(f, "a second args section for {:?}", words.join(" "))
            }
        }
    }
}

/// The script `text`: its steps in order, in their sections.
pub fn parse(text: &str) -> Result<Script, BadScript> {
    let mut sections = vec![Section {
        args: Vec::new(),
        steps: Vec::new(),
    }];
    // Whether the section so far has an `expect` a response can answer,
    // and the sessions an `expect-in` matched in it.
    let mut expected = false;
    let mut expected_in: Vec<String> = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim_start();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let bad = |problem| BadScript {
            line: index + 1,
            problem,
        };
        let (word, rest) = match line.split_once(char::is_whitespace) {
            Some((word, rest)) => (word, rest.trim()),
            None => (line.trim_end(), ""),
        };
        if word == "args" {
            let words: Vec<String> = rest.split_whitespace().map(str::to_owned).collect();
            if words.is_empty() {
                return Err(bad(Problem::Missing {
                    step: "args",
                    what: "a word",
                }));
            }
            if sections.iter().any(|section| section.args == words) {
                return Err(bad(Problem::RepeatedSection { words }));
            }
            sections.push(Section {
                args: words,
                steps: Vec::new(),
            });
            expected = false;
            expected_in.clear();
            continue;
        }
        let step = step(word, rest).map_err(bad)?;
        match &step {
            Step::Expect { .. } => expected = true,
            Step::ExpectIn { session, .. } => {
                expected = true;
                expected_in.push(session.clone());
            }
            Step::RespondIn { session, .. } if !expected_in.contains(session) => {
                return Err(bad(Problem::NoRequestIn {
                    session: session.clone(),
                }));
            }
            // A later run starts here, with no request yet.
            Step::Again => {
                expected = false;
                expected_in.clear();
            }
            Step::Respond { .. } if !expected => {
                return Err(bad(Problem::NoRequest { step: "respond" }));
            }
            Step::RespondError { .. } if !expected => {
                return Err(bad(Problem::NoRequest {
                    step: "respond-error",
                }));
            }
            Step::Record { .. }
            | Step::RecordAll { .. }
            | Step::RecordPrompts { .. }
            | Step::ExpectResponse { .. }
            | Step::RespondIn { .. }
            | Step::Send { .. }
            | Step::SendRaw { .. }
            | Step::SendPart { .. }
            | Step::Respond { .. }
            | Step::RespondError { .. }
            | Step::RespondTo { .. }
            | Step::RespondErrorTo { .. }
            | Step::Stderr { .. }
            | Step::WaitFile { .. }
            | Step::Pace { .. }
            | Step::RecordEnv { .. }
            | Step::RecordMcp { .. }
            | Step::McpStart
            | Step::McpCall { .. }
            | Step::Exit { .. }
            | Step::Once { .. } => {}
        }
        if let Some(section) = sections.last_mut() {
            section.steps.push(step);
        }
    }
    Ok(Script { sections })
}

/// The step `word` with its argument `rest` (trimmed).
fn step(word: &str, rest: &str) -> Result<Step, Problem> {
    let needed = |step: &'static str, what: &'static str| {
        if rest.is_empty() {
            Err(Problem::Missing { step, what })
        } else {
            Ok(rest.to_owned())
        }
    };
    Ok(match word {
        "record" => Step::Record {
            path: needed("record", "a file")?,
        },
        "record-all" => Step::RecordAll {
            path: needed("record-all", "a file")?,
        },
        "record-prompts" => Step::RecordPrompts {
            path: needed("record-prompts", "a file")?,
        },
        "expect" => Step::Expect {
            method: needed("expect", "a method")?,
        },
        "expect-in" => {
            let (session, method) = session_word("expect-in", rest)?;
            if method.is_empty() {
                return Err(Problem::Missing {
                    step: "expect-in",
                    what: "a method",
                });
            }
            Step::ExpectIn {
                session,
                method: method.to_owned(),
            }
        }
        "respond-in" => {
            let (session, result) = session_word("respond-in", rest)?;
            if result.is_empty() {
                return Err(Problem::Missing {
                    step: "respond-in",
                    what: "a JSON result",
                });
            }
            Step::RespondIn {
                session,
                result: json_value("respond-in", result)?,
            }
        }
        "expect-response" => Step::ExpectResponse {
            id: json_value(
                "expect-response",
                &needed("expect-response", "a request id")?,
            )?,
        },
        "send" => {
            let line = needed("send", "a JSON value")?;
            json_value("send", &line)?;
            Step::Send { line }
        }
        "send-raw" => Step::SendRaw {
            text: rest.to_owned(),
        },
        "send-part" => Step::SendPart {
            text: needed("send-part", "some text")?,
        },
        "respond" => Step::Respond {
            result: json_value("respond", &needed("respond", "a JSON result")?)?,
        },
        "respond-error" => {
            let (code, message, data) = error_parts("respond-error", rest)?;
            Step::RespondError {
                code,
                message,
                data,
            }
        }
        "respond-to" => {
            let (id, rest) = request_id("respond-to", rest)?;
            if rest.is_empty() {
                return Err(Problem::Missing {
                    step: "respond-to",
                    what: "a JSON result",
                });
            }
            Step::RespondTo {
                id,
                result: json_value("respond-to", rest)?,
            }
        }
        "respond-error-to" => {
            let (id, rest) = request_id("respond-error-to", rest)?;
            let (code, message, data) = error_parts("respond-error-to", rest)?;
            Step::RespondErrorTo {
                id,
                code,
                message,
                data,
            }
        }
        "stderr" => Step::Stderr {
            text: rest.to_owned(),
        },
        "pace" => {
            let text = needed("pace", "a number of milliseconds")?;
            let ms: u64 = text
                .parse()
                .map_err(|_| Problem::BadMillis { step: "pace", text })?;
            Step::Pace {
                every: Duration::from_millis(ms),
            }
        }
        "wait-file" => Step::WaitFile {
            path: needed("wait-file", "a file")?,
        },
        "record-env" => Step::RecordEnv {
            path: needed("record-env", "a file")?,
        },
        "record-mcp" => Step::RecordMcp {
            path: needed("record-mcp", "a file")?,
        },
        "mcp-start" => Step::McpStart,
        "mcp-call" => {
            let text = needed("mcp-call", "a tool")?;
            let (tool, arguments) = text
                .split_once(char::is_whitespace)
                .map_or((text.as_str(), ""), |(tool, rest)| (tool, rest.trim()));
            let arguments = if arguments.is_empty() {
                json!({})
            } else {
                json_value("mcp-call", arguments)?
            };
            Step::McpCall {
                tool: tool.to_owned(),
                arguments,
            }
        }
        "once" => Step::Once {
            path: needed("once", "a file")?,
        },
        "again" => Step::Again,
        "exit" => {
            let text = needed("exit", "a status")?;
            let code = text
                .parse()
                .map_err(|_| Problem::BadCode { step: "exit", text })?;
            Step::Exit { code }
        }
        _ => {
            return Err(Problem::UnknownStep {
                word: word.to_owned(),
            });
        }
    })
}

/// `text` as exactly one JSON value.
fn json_value(step: &'static str, text: &str) -> Result<Value, Problem> {
    serde_json::from_str(text).map_err(|error| Problem::BadJson {
        step,
        error: error.to_string(),
    })
}

/// The ACP session an `expect-in` or `respond-in` starts with (one word),
/// and the text after it, trimmed.
fn session_word<'a>(step: &'static str, rest: &'a str) -> Result<(String, &'a str), Problem> {
    let (session, after) = rest
        .split_once(char::is_whitespace)
        .map_or((rest, ""), |(session, after)| (session, after.trim()));
    if session.is_empty() {
        return Err(Problem::Missing {
            step,
            what: "a session",
        });
    }
    Ok((session.to_owned(), after))
}

/// The request id a `respond-to` or `respond-error-to` starts with (one
/// JSON value), and the text after it.
fn request_id<'a>(step: &'static str, rest: &'a str) -> Result<(Value, &'a str), Problem> {
    let mut values = serde_json::Deserializer::from_str(rest).into_iter::<Value>();
    let id = match values.next() {
        Some(Ok(id)) => id,
        Some(Err(error)) => {
            return Err(Problem::BadJson {
                step,
                error: error.to_string(),
            });
        }
        None => {
            return Err(Problem::Missing {
                step,
                what: "a request id",
            });
        }
    };
    let after = rest.get(values.byte_offset()..).unwrap_or_default();
    Ok((id, after.trim()))
}

/// An error answer's `<code> <message> [<data>]`, for `step`.
fn error_parts(step: &'static str, rest: &str) -> Result<(i64, String, Option<Value>), Problem> {
    let (code, rest) = rest
        .split_once(char::is_whitespace)
        .map_or((rest, ""), |(code, rest)| (code, rest.trim_start()));
    if code.is_empty() {
        return Err(Problem::Missing {
            step,
            what: "a code",
        });
    }
    let code = code.parse().map_err(|_| Problem::BadCode {
        step,
        text: code.to_owned(),
    })?;
    if rest.is_empty() {
        return Err(Problem::Missing {
            step,
            what: "a message",
        });
    }
    let (message, rest) = if rest.starts_with('"') {
        // A JSON string, and what follows it.
        let mut values = serde_json::Deserializer::from_str(rest).into_iter::<String>();
        let message = match values.next() {
            Some(Ok(message)) => message,
            Some(Err(error)) => {
                return Err(Problem::BadJson {
                    step,
                    error: error.to_string(),
                });
            }
            None => {
                return Err(Problem::Missing {
                    step,
                    what: "a message",
                });
            }
        };
        let after = rest.get(values.byte_offset()..).unwrap_or_default();
        (message, after.trim())
    } else {
        rest.split_once(char::is_whitespace)
            .map_or((rest.to_owned(), ""), |(word, rest)| {
                (word.to_owned(), rest.trim())
            })
    };
    let data = if rest.is_empty() {
        None
    } else {
        Some(json_value(step, rest)?)
    };
    Ok((code, message, data))
}

/// What `record-env` writes of the environment `vars`: one `KEY=value`
/// line per variable, sorted by name (a value's own line breaks are
/// written as they are).
pub fn env_text(vars: impl IntoIterator<Item = (String, String)>) -> String {
    let mut vars: Vec<(String, String)> = vars.into_iter().collect();
    vars.sort();
    vars.iter()
        .map(|(key, value)| format!("{key}={value}\n"))
        .collect()
}

/// What the player reads of a line from stdin.
#[derive(Debug, Clone, PartialEq)]
pub struct Received {
    /// Its `method`, for a request or a notification.
    pub method: Option<String>,
    /// Its `id`, for a request (or a response).
    pub id: Option<Value>,
    /// The ACP session its `params.sessionId` names, if any.
    pub session: Option<String>,
    /// The MCP server a `session/new`, `session/load` or `session/resume`
    /// gives the agent to run, if it gives one.
    pub server: Option<McpServer>,
}

/// An MCP server an agent is given to start, as a client names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpServer {
    /// The name the conversation gave it, which an agent that joins it to
    /// a tool's name (`mcp__NAME__TOOL`) calls the server by.
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

impl McpServer {
    /// The first server of `params.mcpServers` that names a command.
    fn of(params: &Value) -> Option<Self> {
        let text = |value: &Value| value.as_str().map(str::to_owned);
        let server = params
            .get("mcpServers")?
            .as_array()?
            .iter()
            .find(|server| server.get("command").is_some_and(Value::is_string))?;
        let args = server.get("args").and_then(Value::as_array);
        let env = server.get("env").and_then(Value::as_array);
        Some(Self {
            name: server.get("name").and_then(text).unwrap_or_default(),
            command: text(server.get("command")?)?,
            args: args
                .map(|args| args.iter().filter_map(text).collect())
                .unwrap_or_default(),
            env: env
                .map(|env| {
                    env.iter()
                        .filter_map(|variable| {
                            Some((text(variable.get("name")?)?, text(variable.get("value")?)?))
                        })
                        .collect()
                })
                .unwrap_or_default(),
        })
    }
}

/// What a script writes where the name of its MCP server goes: the name is
/// made at each start, so a `send` can't spell it.
pub const SERVER_NAME: &str = "<mcp-server>";

/// `line` with [`SERVER_NAME`] replaced by the name of `server`, the last
/// one a conversation gave the agent; as it is when there is none.
pub fn with_server(line: &str, server: Option<&McpServer>) -> String {
    match server {
        Some(server) => line.replace(SERVER_NAME, &server.name),
        None => line.to_owned(),
    }
}

/// The lines a client says to an MCP server over its standard input: its
/// handshake, then one call. Whole lines, each ending in a line feed.
pub fn mcp_initialize_line() -> String {
    format!(
        "{}\n",
        json!({"jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "brindle-fake-acp-agent", "version": "0"}}})
    )
}

/// The client's notice that it has initialized.
pub fn mcp_initialized_line() -> String {
    format!(
        "{}\n",
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
    )
}

/// A `tools/call` of `tool` with `arguments`, as request `id`.
pub fn mcp_call_line(id: u64, tool: &str, arguments: &Value) -> String {
    format!(
        "{}\n",
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": tool, "arguments": arguments}})
    )
}

/// Whether `line` is the answer to the MCP request `id`.
pub fn mcp_answers(line: &str, id: u64) -> bool {
    serde_json::from_str::<Value>(line)
        .is_ok_and(|value| value.get("method").is_none() && value.get("id") == Some(&json!(id)))
}

impl Received {
    /// `line` as a JSON-RPC message, or `None` for a line that isn't a JSON
    /// object.
    pub fn parse(line: &[u8]) -> Option<Self> {
        let value: Map<String, Value> = serde_json::from_slice(line).ok()?;
        let method = value.get("method").and_then(Value::as_str);
        let opens = matches!(
            method,
            Some("session/new" | "session/load" | "session/resume")
        );
        Some(Self {
            server: value
                .get("params")
                .filter(|_| opens)
                .and_then(McpServer::of),
            method: value
                .get("method")
                .and_then(Value::as_str)
                .map(str::to_owned),
            id: value.get("id").filter(|id| !id.is_null()).cloned(),
            session: value
                .get("params")
                .and_then(|params| params.get("sessionId"))
                .and_then(Value::as_str)
                .map(str::to_owned),
        })
    }

    /// Whether it is a message with `method` naming ACP session `session`.
    pub fn is_in(&self, session: &str, method: &str) -> bool {
        self.method.as_deref() == Some(method) && self.session.as_deref() == Some(session)
    }

    /// Whether it is the response to request `id`: no method, that id.
    pub fn answers(&self, id: &Value) -> bool {
        self.method.is_none() && self.id.as_ref() == Some(id)
    }
}

/// FNV-1a's 64-bit hash of `bytes`, as 16 hex digits: what a prompt's
/// summary names an image or a resource by.
pub fn hash(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// Standard base64 (padded) decoded, or `None` for text that isn't.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let value = |symbol: u8| -> Option<u32> {
        Some(match symbol {
            b'A'..=b'Z' => symbol - b'A',
            b'a'..=b'z' => symbol - b'a' + 26,
            b'0'..=b'9' => symbol - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for quad in bytes.chunks(4) {
        let pad = quad.iter().rev().take_while(|symbol| **symbol == b'=').count();
        if pad > 2 {
            return None;
        }
        let mut n = 0;
        for symbol in &quad[..4 - pad] {
            n = n << 6 | value(*symbol)?;
        }
        n <<= 6 * pad as u32;
        out.extend_from_slice(&[(n >> 16) as u8, (n >> 8) as u8, n as u8][..3 - pad]);
    }
    Some(out)
}

/// A `session/prompt` line, or a `_session/steering` one, whose content
/// blocks are a prompt's, summed up (`record-prompts`): `{"parts": […]}`,
/// each content block as its type and size: a text's bytes, an image's
/// MIME type, decoded bytes and hash, a resource's URI, bytes and hash, a
/// link's URI and name. `None` for any other line.
pub fn prompt_summary(line: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(line).ok()?;
    if value["method"] != "session/prompt" && value["method"] != "_session/steering" {
        return None;
    }
    let parts: Vec<Value> = value["params"]["prompt"]
        .as_array()?
        .iter()
        .map(|block| {
            let text = |key: &str| block[key].as_str().unwrap_or_default();
            match text("type") {
                "text" => json!({"type": "text", "bytes": text("text").len()}),
                "image" => {
                    let decoded = base64_decode(text("data"));
                    json!({
                        "type": "image",
                        "mimeType": text("mimeType"),
                        "bytes": decoded.as_ref().map(Vec::len),
                        "hash": decoded.as_deref().map(hash),
                    })
                }
                "resource" => {
                    let resource = &block["resource"];
                    let body = resource["text"].as_str().unwrap_or_default();
                    json!({
                        "type": "resource",
                        "uri": resource["uri"],
                        "bytes": body.len(),
                        "hash": hash(body.as_bytes()),
                    })
                }
                "resource_link" => json!({"type": "resource_link", "uri": block["uri"], "name": block["name"]}),
                other => json!({"type": other}),
            }
        })
        .collect();
    let mut line = json!({ "parts": parts }).to_string();
    line.push('\n');
    Some(line)
}

/// The line answering request `id` with `result`, ending in `\n`.
pub fn result_line(id: &Value, result: &Value) -> String {
    let mut line = json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string();
    line.push('\n');
    line
}

/// The line answering request `id` with an error, ending in `\n`; `data`
/// is left out when there is none.
pub fn error_line(id: &Value, code: i64, message: &str, data: Option<&Value>) -> String {
    let mut error = json!({ "code": code, "message": message });
    if let (Some(data), Some(object)) = (data, error.as_object_mut()) {
        object.insert("data".to_owned(), data.clone());
    }
    let mut line = json!({ "jsonrpc": "2.0", "id": id, "error": error }).to_string();
    line.push('\n');
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The steps `text` plays with no arguments.
    fn steps(text: &str) -> Result<Vec<Step>, BadScript> {
        parse(text).map(|script| script.steps_for(&[]).unwrap_or_default().to_vec())
    }

    fn one(text: &str) -> Step {
        let steps = steps(text).unwrap_or_else(|bad| panic!("{text:?}: {bad}"));
        assert_eq!(steps.len(), 1, "{steps:?}");
        steps.into_iter().next().expect("one step")
    }

    /// `text`'s last step, after an `expect` so a response may follow.
    fn answer(text: &str) -> Step {
        let steps = steps(&format!("expect session/new\n{text}"))
            .unwrap_or_else(|bad| panic!("{text:?}: {bad}"));
        steps.last().cloned().expect("a step")
    }

    fn problem(text: &str) -> BadScript {
        parse(text).expect_err("a bad script")
    }

    // --- each step --------------------------------------------------------

    #[test]
    fn record_names_the_file_expected_messages_go_to() {
        assert_eq!(
            one("record /tmp/case dir/got.jsonl"),
            Step::Record {
                path: "/tmp/case dir/got.jsonl".into()
            }
        );
    }

    #[test]
    fn record_all_names_the_file_every_message_goes_to() {
        assert_eq!(
            one("record-all /tmp/case/all.jsonl"),
            Step::RecordAll {
                path: "/tmp/case/all.jsonl".into()
            }
        );
        assert_eq!(
            problem("record-all").problem,
            Problem::Missing {
                step: "record-all",
                what: "a file"
            }
        );
    }

    /// OpenSpec change `agents-prompt-images`, task 3.1.
    #[test]
    fn record_prompts_names_the_file_prompts_are_summed_up_in() {
        assert_eq!(
            one("record-prompts /tmp/case/prompts.jsonl"),
            Step::RecordPrompts {
                path: "/tmp/case/prompts.jsonl".into()
            }
        );
        assert_eq!(
            problem("record-prompts").problem,
            Problem::Missing {
                step: "record-prompts",
                what: "a file"
            }
        );
    }

    /// FNV-1a's published values, and base64 both ways with its padding.
    #[test]
    fn the_hash_and_base64_are_the_standard_ones() {
        assert_eq!(hash(b""), "cbf29ce484222325");
        assert_eq!(hash(b"a"), "af63dc4c8601ec8c");
        assert_eq!(hash(b"foobar"), "85944171f73967e8");
        for (text, bytes) in [("", ""), ("Zg==", "f"), ("Zm8=", "fo"), ("Zm9v", "foo"), ("Zm9vYmFy", "foobar")] {
            assert_eq!(base64_decode(text).as_deref(), Some(bytes.as_bytes()), "{text}");
        }
        assert_eq!(base64_decode("iVBORw0KGgo=").as_deref(), Some(&b"\x89PNG\r\n\x1a\n"[..]));
        assert_eq!(base64_decode("+/+/").as_deref(), Some(&[0xfb, 0xff, 0xbf][..]));
        for bad in ["Zg=", "Z===", "Zm9*", "Zg==Zg"] {
            assert_eq!(base64_decode(bad), None, "{bad}");
        }
    }

    /// A prompt is summed up part by part; any other line isn't.
    #[test]
    fn a_prompt_is_summed_up_by_its_parts_kinds_sizes_and_hashes() {
        let line = json!({"jsonrpc": "2.0", "id": 3, "method": "session/prompt", "params": {"sessionId": "s1", "prompt": [
            {"type": "text", "text": "look"},
            {"type": "image", "data": "iVBORw0KGgo=", "mimeType": "image/png"},
            {"type": "resource", "resource": {"uri": "file:///s/2", "mimeType": "text/plain", "text": "foobar"}},
            {"type": "resource_link", "uri": "file:///s/3", "name": "big"},
            {"type": "audio"},
        ]}})
        .to_string();
        let summary: Value = serde_json::from_str(&prompt_summary(line.as_bytes()).unwrap()).unwrap();
        assert_eq!(
            summary,
            json!({"parts": [
                {"type": "text", "bytes": 4},
                {"type": "image", "mimeType": "image/png", "bytes": 8, "hash": hash(b"\x89PNG\r\n\x1a\n")},
                {"type": "resource", "uri": "file:///s/2", "bytes": 6, "hash": "85944171f73967e8"},
                {"type": "resource_link", "uri": "file:///s/3", "name": "big"},
                {"type": "audio"},
            ]})
        );
        assert_eq!(prompt_summary(br#"{"jsonrpc":"2.0","id":1,"method":"session/new"}"#), None);
        assert_eq!(prompt_summary(b"not json"), None);
    }

    #[test]
    fn expect_names_a_method() {
        assert_eq!(
            one("expect session/prompt"),
            Step::Expect {
                method: "session/prompt".into()
            }
        );
    }

    #[test]
    fn expect_response_names_the_agents_request_id_as_json() {
        assert_eq!(
            one(r#"expect-response "perm-1""#),
            Step::ExpectResponse { id: json!("perm-1") }
        );
        assert_eq!(one("expect-response 7"), Step::ExpectResponse { id: json!(7) });
        assert_eq!(
            problem("expect-response").problem,
            Problem::Missing {
                step: "expect-response",
                what: "a request id"
            }
        );
        assert!(matches!(
            problem("expect-response perm-1").problem,
            Problem::BadJson {
                step: "expect-response",
                ..
            }
        ));
    }

    #[test]
    fn send_keeps_its_json_exactly_as_written() {
        let line = r#"{"jsonrpc":"2.0", "method":"session/update","params":{"b":1,"a":2}}"#;
        assert_eq!(
            one(&format!("send {line}")),
            Step::Send { line: line.into() }
        );
    }

    /// The updates the OpenSpec change `agents-ui-reference-gaps` plays,
    /// as `docs/reference/e2e.md` shows them: a mid-turn user chunk, a
    /// `resource_link` chunk, and a tool call sent `pending` and completed
    /// by a later update, each a `send` kept as written.
    #[test]
    fn send_plays_relayed_text_a_link_and_a_pending_tool_call() {
        let lines = [
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"[Request interrupted by user]"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"resource_link","uri":"https://docs.rs/serde","name":"serde","title":"serde - Rust"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call","toolCallId":"c1","title":"Read n.md","kind":"read","status":"pending"}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed"}}}"#,
        ];
        for line in lines {
            assert_eq!(one(&format!("send {line}")), Step::Send { line: line.into() });
        }
    }

    /// An agent that manages its conversations (OpenSpec change
    /// `agents-air-session-management`, task 4.2) needs no step of its own:
    /// its AIR `initialize` answer, cursors and message ids are `respond`s
    /// and `send`s of whole lines, and `_session/rewind`, `session/fork`,
    /// `_session/archive`, `_session/unarchive`, `_session/rename` and the
    /// index's `session/list` are methods an `expect` names, answered by
    /// `respond` or `respond-error` with the captured shapes.
    #[test]
    fn steps_play_an_agent_that_manages_its_conversations() {
        let initialize = r#"{"protocolVersion":1,"agentInfo":{"name":"fake","version":"1.0"},"agentCapabilities":{"loadSession":true,"sessionCapabilities":{"resume":{},"list":{},"fork":{},"close":{}}},"_meta":{"jetbrains":{"air":{"version":1,"capabilities":["sessionIndex","sessionArchive","sessionRename","sessionRewind"]}}}}"#;
        assert_eq!(
            answer(&format!("respond {initialize}")),
            Step::Respond { result: serde_json::from_str(initialize).expect("JSON") }
        );
        let lines = [
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"One"},"messageId":"m1"}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"cursor_update","cursorId":"c2","capabilities":{"fork":{},"rewind":{}},"anchor":{"type":"agent_message","messageId":"m1","position":"after"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"cursor_update","cursorId":"c2","capabilities":null}}}"#,
        ];
        for line in lines {
            assert_eq!(one(&format!("send {line}")), Step::Send { line: line.into() });
        }
        for method in ["_session/rewind", "session/fork", "_session/archive", "_session/unarchive", "_session/rename", "session/list"] {
            assert_eq!(one(&format!("expect {method}")), Step::Expect { method: method.into() });
        }
        let answers = [
            (r#"respond {"rewound":true}"#, json!({"rewound": true})),
            (r#"respond {"rewound":false,"reason":"backgroundWork"}"#, json!({"rewound": false, "reason": "backgroundWork"})),
            (r#"respond {"sessionId":"f1"}"#, json!({"sessionId": "f1"})),
            ("respond {}", json!({})),
            (
                r#"respond {"sessions":[{"sessionId":"c7","cwd":"/w","_meta":{"jetbrains":{"air":{"version":1,"archived":true,"state":"requires_action"}}}}],"nextCursor":null}"#,
                json!({"sessions": [{"sessionId": "c7", "cwd": "/w", "_meta": {"jetbrains": {"air": {"version": 1, "archived": true, "state": "requires_action"}}}}], "nextCursor": null}),
            ),
        ];
        for (line, result) in answers {
            assert_eq!(answer(line), Step::Respond { result });
        }
        let refusals = [
            (r#"respond-error -32602 "Invalid params" {"cursorId":"c2"}"#, -32602, "Invalid params", json!({"cursorId": "c2"})),
            (r#"respond-error -32600 "Invalid request" {"reason":"archived"}"#, -32600, "Invalid request", json!({"reason": "archived"})),
            (r#"respond-error -32603 "Internal error" {"details":"session c7 is archived"}"#, -32603, "Internal error", json!({"details": "session c7 is archived"})),
        ];
        for (line, code, message, data) in refusals {
            assert_eq!(answer(line), Step::RespondError { code, message: message.into(), data: Some(data) });
        }
    }

    /// An agent's background work (OpenSpec change
    /// `agents-air-background-work`, task 4.1) needs no step of its own
    /// either: its goal control is in its AIR `initialize` answer; a
    /// subagent's spawn, its own text and tool calls on its session, its
    /// permission request (a `send` with an id the agent's
    /// `expect-response` then waits on) and its end, a task's spawn,
    /// progress and state, and a goal's snapshots are `send`s of whole
    /// lines in the captures' shapes (B2, B3, B10, B12); and
    /// `_session/async_task/stop` and `_session/goal` are methods an
    /// `expect` names, answered as the captures were.
    #[test]
    fn steps_play_an_agent_with_background_work() {
        let initialize = r#"{"protocolVersion":1,"agentInfo":{"name":"fake","version":"1.0"},"agentCapabilities":{"loadSession":true},"_meta":{"jetbrains":{"air":{"version":1,"capabilities":["asyncTasks","nativeSubagentSessions","backgroundSubagents"],"goal":{"version":1,"controlMethod":"_session/goal","actions":["set","pause","resume","clear"]}}}}}"#;
        assert_eq!(
            answer(&format!("respond {initialize}")),
            Step::Respond { result: serde_json::from_str(initialize).expect("JSON") }
        );
        let lines = [
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"subagent_spawned","subagentSessionId":"c1","name":"Run echo child","task":"Run echo child.","prompt":"Run echo child.","capabilities":{}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"c1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Found three."}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"c1","update":{"_meta":{"claudeCode":{"toolName":"Bash","parentToolUseId":"toolu_1"}},"toolCallId":"toolu_2","sessionUpdate":"tool_call","title":"echo child","kind":"execute","status":"pending"}}}"#,
            r#"{"jsonrpc":"2.0","id":"p1","method":"session/request_permission","params":{"toolCall":{"toolCallId":"toolu_2","title":"echo child"},"options":[{"optionId":"allow-once","name":"Yes","kind":"allow_once"},{"optionId":"reject","name":"No","kind":"reject_once"}],"sessionId":"c1"}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"subagent_state_update","subagentSessionId":"c1","state":"completed"}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"async_task_spawned","asyncTaskId":"b1","name":"Ping localhost","taskType":"shell","description":"Ping localhost","showInTranscript":false,"canStop":true,"toolCallId":"toolu_3"}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"async_task_progress","asyncTaskId":"b1","outputFilePath":"/tmp/b1.output"}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"async_task_state_update","asyncTaskId":"b1","state":"stopped"}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"session_info_update","_meta":{"jetbrains":{"air":{"version":1,"goal":{"objective":"List three fruits","status":"paused","tokenBudget":null,"tokensUsed":6149,"timeUsedSeconds":17,"createdAt":1797033871000,"updatedAt":1797033908000,"controlMethod":"_session/goal"}}}}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"session_info_update","_meta":{"jetbrains":{"air":{"version":1,"goal":null}}}}}}"#,
        ];
        for line in lines {
            assert_eq!(one(&format!("send {line}")), Step::Send { line: line.into() });
        }
        assert_eq!(one(r#"expect-response "p1""#), Step::ExpectResponse { id: json!("p1") });
        for method in ["_session/async_task/stop", "_session/goal"] {
            assert_eq!(one(&format!("expect {method}")), Step::Expect { method: method.into() });
        }
        for (line, result) in [
            (r#"respond {"stopped":true}"#, json!({"stopped": true})),
            (r#"respond {"stopped":false}"#, json!({"stopped": false})),
            ("respond {}", json!({})),
        ] {
            assert_eq!(answer(line), Step::Respond { result });
        }
        assert_eq!(
            answer(r#"respond-error -32602 "goal action must be \"set\" or \"clear\"""#),
            Step::RespondError { code: -32602, message: r#"goal action must be "set" or "clear""#.into(), data: None }
        );
    }

    /// An agent that takes a message into its running turn (OpenSpec change
    /// `agents-prompt-ghost-text-send-now`, task 2.7) needs no step of its
    /// own: it says so in its `initialize` answer's `_meta`,
    /// `_session/steering` is a method an `expect` names, and it answers as
    /// the captures did: taken, no turn to take it, or refused. The turn is
    /// then ended by `respond-in`, since `respond` answers the steer. Its
    /// message is summed up as a prompt's.
    #[test]
    fn steps_play_an_agent_that_takes_a_message_into_its_turn() {
        let initialize = r#"{"protocolVersion":1,"agentInfo":{"name":"fake","version":"1.0"},"_meta":{"steering":{"supported":true}}}"#;
        assert_eq!(
            answer(&format!("respond {initialize}")),
            Step::Respond { result: serde_json::from_str(initialize).expect("JSON") }
        );
        assert_eq!(one("expect _session/steering"), Step::Expect { method: "_session/steering".into() });
        for (line, result) in [
            (r#"respond {"outcome":"injected"}"#, json!({"outcome": "injected"})),
            (
                r#"respond {"outcome":"promptRequired","reason":"noRunningTurn"}"#,
                json!({"outcome": "promptRequired", "reason": "noRunningTurn"}),
            ),
        ] {
            assert_eq!(answer(line), Step::Respond { result });
        }
        assert_eq!(
            answer(r#"respond-error -32602 "The current model does not support image input""#),
            Step::RespondError { code: -32602, message: "The current model does not support image input".into(), data: None }
        );
        let script = "expect-in s1 session/prompt\nexpect _session/steering\nrespond {\"outcome\":\"injected\"}\nrespond-in s1 {\"stopReason\":\"end_turn\"}";
        assert_eq!(
            steps(script).unwrap().last(),
            Some(&Step::RespondIn { session: "s1".into(), result: json!({"stopReason": "end_turn"}) })
        );
        let steer = json!({"jsonrpc": "2.0", "id": 4, "method": "_session/steering",
            "params": {"sessionId": "s1", "prompt": [{"type": "text", "text": "next"}],
                "_meta": {"steering": {"idleBehavior": "promptRequired"}}}});
        let summary = prompt_summary(steer.to_string().as_bytes()).expect("a summary");
        assert_eq!(
            serde_json::from_str::<Value>(&summary).expect("JSON"),
            json!({"parts": [{"type": "text", "bytes": 4}]})
        );
    }

    #[test]
    fn send_raw_keeps_any_text_even_none() {
        assert_eq!(
            one("send-raw hello {world"),
            Step::SendRaw {
                text: "hello {world".into()
            }
        );
        assert_eq!(
            one("send-raw"),
            Step::SendRaw {
                text: String::new()
            }
        );
    }

    #[test]
    fn send_part_keeps_its_text_and_needs_some() {
        assert_eq!(
            one(r#"send-part {"jsonrpc":"2.0","#),
            Step::SendPart {
                text: r#"{"jsonrpc":"2.0","#.into()
            }
        );
        assert!(parse("send-part\n").is_err());
    }

    #[test]
    fn respond_takes_a_json_result() {
        assert_eq!(
            answer(r#"respond {"sessionId":"s1"}"#),
            Step::Respond {
                result: json!({"sessionId": "s1"})
            }
        );
        assert_eq!(
            answer("respond null"),
            Step::Respond {
                result: Value::Null
            }
        );
    }

    #[test]
    fn respond_error_takes_a_code_and_a_one_word_message() {
        assert_eq!(
            answer("respond-error -32000 auth_required"),
            Step::RespondError {
                code: -32000,
                message: "auth_required".into(),
                data: None
            }
        );
    }

    #[test]
    fn respond_error_takes_a_quoted_message_with_spaces() {
        assert_eq!(
            answer(r#"respond-error -32000 "run agent login""#),
            Step::RespondError {
                code: -32000,
                message: "run agent login".into(),
                data: None
            }
        );
    }

    #[test]
    fn respond_error_takes_its_data_after_the_message() {
        let expected = Step::RespondError {
            code: -32022,
            message: "Unsupported protocol version".into(),
            data: Some(json!({"requested": 1, "supported": [2]})),
        };
        assert_eq!(
            answer(
                r#"respond-error -32022 "Unsupported protocol version" {"requested":1,"supported":[2]}"#
            ),
            expected
        );
        assert_eq!(
            answer(r#"respond-error -32022 unsupported {"requested":1}"#),
            Step::RespondError {
                code: -32022,
                message: "unsupported".into(),
                data: Some(json!({"requested": 1})),
            }
        );
    }

    #[test]
    fn stderr_keeps_its_text() {
        assert_eq!(
            one("stderr fatal: no model"),
            Step::Stderr {
                text: "fatal: no model".into()
            }
        );
    }

    #[test]
    fn wait_file_names_the_gate() {
        assert_eq!(
            one("wait-file /tmp/case/go"),
            Step::WaitFile {
                path: "/tmp/case/go".into()
            }
        );
    }

    #[test]
    fn pace_takes_milliseconds_and_refuses_anything_else() {
        assert_eq!(
            one("pace 10"),
            Step::Pace {
                every: Duration::from_millis(10)
            }
        );
        assert_eq!(
            one("pace 0"),
            Step::Pace {
                every: Duration::ZERO
            }
        );
        let bad = problem("send-raw hi\npace");
        assert_eq!(bad.line, 2, "the line is named");
        assert_eq!(
            bad.problem,
            Problem::Missing {
                step: "pace",
                what: "a number of milliseconds"
            }
        );
        for text in ["-5", "1.5", "ten", "10ms"] {
            let bad = problem(&format!("pace {text}"));
            assert_eq!(bad.line, 1);
            assert_eq!(
                bad.problem,
                Problem::BadMillis {
                    step: "pace",
                    text: text.into()
                },
                "{text}"
            );
            assert!(
                bad.to_string().contains("milliseconds"),
                "{bad}"
            );
        }
    }

    /// OpenSpec change `agents-clear-rename`: a restart plays another part.
    #[test]
    fn once_names_its_file_and_again_starts_a_later_runs_part_with_no_request() {
        assert_eq!(one("once /tmp/case/ran"), Step::Once { path: "/tmp/case/ran".into() });
        assert_eq!(one("again"), Step::Again);
        assert_eq!(
            problem("once").problem,
            Problem::Missing {
                step: "once",
                what: "a file"
            }
        );
        let script = "once /tmp/ran\nexpect initialize\nrespond {}\nagain\nexpect initialize\nrespond-error -32603 broken";
        assert_eq!(steps(script).map(|steps| steps.len()), Ok(6));
        // After `again` a response needs an expect of its own.
        let bad = problem("once /tmp/ran\nexpect initialize\nagain\nrespond {}");
        assert_eq!((bad.line, bad.problem), (4, Problem::NoRequest { step: "respond" }));
    }

    #[test]
    fn exit_takes_a_status_negative_ones_included() {
        assert_eq!(one("exit 0"), Step::Exit { code: 0 });
        assert_eq!(one("exit -1"), Step::Exit { code: -1 });
    }

    #[test]
    fn respond_to_answers_a_request_named_by_its_json_id_with_no_expect_needed() {
        assert_eq!(
            one("respond-to 3 {}"),
            Step::RespondTo {
                id: json!(3),
                result: json!({})
            }
        );
        assert_eq!(
            one(r#"respond-to "auth-1" {"ok":true}"#),
            Step::RespondTo {
                id: json!("auth-1"),
                result: json!({"ok": true})
            }
        );
        let missing = |text: &str| problem(text).problem;
        assert_eq!(
            missing("respond-to"),
            Problem::Missing {
                step: "respond-to",
                what: "a request id"
            }
        );
        assert_eq!(
            missing("respond-to 3"),
            Problem::Missing {
                step: "respond-to",
                what: "a JSON result"
            }
        );
        assert!(matches!(
            missing("respond-to auth-1 {}"),
            Problem::BadJson {
                step: "respond-to",
                ..
            }
        ));
        assert!(matches!(
            missing("respond-to 3 {} {}"),
            Problem::BadJson {
                step: "respond-to",
                ..
            }
        ));
    }

    #[test]
    fn respond_error_to_takes_an_id_then_respond_errors_arguments() {
        assert_eq!(
            one(r#"respond-error-to 3 -32000 "browser login timed out""#),
            Step::RespondErrorTo {
                id: json!(3),
                code: -32000,
                message: "browser login timed out".into(),
                data: None
            }
        );
        assert_eq!(
            one(r#"respond-error-to "a" -32800 cancelled {"why":"user"}"#),
            Step::RespondErrorTo {
                id: json!("a"),
                code: -32800,
                message: "cancelled".into(),
                data: Some(json!({"why": "user"}))
            }
        );
        let missing = |text: &str| problem(text).problem;
        assert_eq!(
            missing("respond-error-to 3"),
            Problem::Missing {
                step: "respond-error-to",
                what: "a code"
            }
        );
        assert_eq!(
            missing("respond-error-to 3 -32000"),
            Problem::Missing {
                step: "respond-error-to",
                what: "a message"
            }
        );
        assert_eq!(
            missing("respond-error-to 3 x y"),
            Problem::BadCode {
                step: "respond-error-to",
                text: "x".into()
            }
        );
    }

    #[test]
    fn record_env_names_its_file() {
        assert_eq!(
            one("record-env /tmp/case/env.txt"),
            Step::RecordEnv {
                path: "/tmp/case/env.txt".into()
            }
        );
        assert_eq!(
            problem("record-env").problem,
            Problem::Missing {
                step: "record-env",
                what: "a file"
            }
        );
    }

    #[test]
    fn the_environment_is_written_sorted_one_variable_a_line() {
        let vars = [
            ("PATH", "/usr/bin"),
            ("LOGIN_MODE", "device"),
            ("A", ""),
            ("EQ", "a=b"),
        ]
        .map(|(key, value)| (key.to_owned(), value.to_owned()));
        assert_eq!(
            env_text(vars),
            "A=\nEQ=a=b\nLOGIN_MODE=device\nPATH=/usr/bin\n"
        );
        assert_eq!(env_text([]), "");
    }

    #[test]
    fn args_sections_are_chosen_by_the_agents_exact_arguments() {
        let script = parse(
            "expect initialize\nrespond {}\n\
             args login\nexit 0\n\
             args login --device\n  stderr device\nexit 1\n",
        )
        .expect("a script");
        let words = |words: &[&str]| words.iter().map(|word| word.to_string()).collect::<Vec<_>>();
        assert_eq!(
            script.steps_for(&[]),
            Some(
                &[
                    Step::Expect {
                        method: "initialize".into()
                    },
                    Step::Respond { result: json!({}) },
                ][..]
            )
        );
        assert_eq!(
            script.steps_for(&words(&["login"])),
            Some(&[Step::Exit { code: 0 }][..])
        );
        assert_eq!(
            script.steps_for(&words(&["login", "--device"])),
            Some(
                &[
                    Step::Stderr {
                        text: "device".into()
                    },
                    Step::Exit { code: 1 },
                ][..]
            )
        );
        // Exactly those words, in that order.
        assert_eq!(script.steps_for(&words(&["--device", "login"])), None);
        assert_eq!(script.steps_for(&words(&["logout"])), None);
        // A script with no sections plays only without arguments.
        let plain = parse("exit 0").expect("a script");
        assert_eq!(plain.steps_for(&words(&["login"])), None);
        assert_eq!(plain.steps_for(&[]), Some(&[Step::Exit { code: 0 }][..]));
    }

    #[test]
    fn an_args_section_needs_words_of_its_own_and_its_own_expect() {
        assert_eq!(
            problem("exit 0\nargs").problem,
            Problem::Missing {
                step: "args",
                what: "a word"
            }
        );
        let repeated = problem("args login\nexit 0\nargs  login \nexit 1");
        assert_eq!(
            repeated,
            BadScript {
                line: 3,
                problem: Problem::RepeatedSection {
                    words: vec!["login".into()]
                }
            }
        );
        assert_eq!(
            repeated.to_string(),
            "line 3: a second args section for \"login\""
        );
        // An `expect` in an earlier section answers nothing in this one.
        assert_eq!(
            problem("expect initialize\nargs login\nrespond {}").problem,
            Problem::NoRequest { step: "respond" }
        );
    }

    /// Task 5.1 of `agents-air-codex`: a script playing Codex's AIR
    /// records, as the zone's real-core tests send them: a
    /// `collaboration_mode` option, a command whose `commandAction` sets
    /// it, and agent chunks with a phase; each `send` kept whole.
    #[test]
    fn a_codex_script_parses() {
        let air = |record: Value| json!({"jetbrains": {"air": record}});
        let answer = json!({"sessionId": "s1", "configOptions": [{
            "id": "collaboration_mode", "name": "Collaboration mode", "type": "select", "currentValue": "default",
            "options": [{"value": "default", "name": "Default"}, {"value": "plan", "name": "Plan"}]}]});
        let commands = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": {
            "sessionUpdate": "available_commands_update",
            "availableCommands": [{"name": "plan", "description": "Plan first", "_meta": air(json!({"version": 1,
                "commandAction": {"kind": "setConfigOption", "configId": "collaboration_mode", "value": "plan",
                    "resetValue": "default", "presentation": "state"}}))}]}}});
        let chunk = |phase: &str, text: &str| {
            json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": {
                "sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text},
                "_meta": air(json!({"version": 1, "phase": phase}))}}})
        };
        let (commentary, answer_chunk) = (chunk("commentary", "Checking."), chunk("final_answer", "Done."));
        let text = format!(
            "expect initialize\n\
             respond {{\"protocolVersion\":1}}\n\
             expect session/new\n\
             respond {answer}\n\
             send {commands}\n\
             expect session/set_config_option\n\
             respond {{\"configOptions\":[]}}\n\
             expect session/prompt\n\
             send {commentary}\n\
             send {answer_chunk}\n\
             respond {{\"stopReason\":\"end_turn\"}}\n"
        );
        let script = parse(&text).unwrap_or_else(|bad| panic!("{bad}"));
        let steps = script.steps_for(&[]).expect("the agent's steps");
        assert_eq!(steps.len(), 11, "{steps:?}");
        assert_eq!(steps[3], Step::Respond { result: answer });
        assert_eq!(steps[4], Step::Send { line: commands.to_string() });
        assert_eq!(steps[8], Step::Send { line: commentary.to_string() });
        assert_eq!(steps[9], Step::Send { line: answer_chunk.to_string() });
    }

    /// Task 4.1 of `agents-login`: a script playing an agent that offers
    /// login methods, has a login cancelled, answers the cancelled
    /// `authenticate` late and the next one on time; and its login
    /// program's section.
    #[test]
    fn a_login_script_parses() {
        let initialize = json!({
            "protocolVersion": 1,
            "authMethods": [
                {"id": "oauth", "name": "Log in with a browser"},
                {"id": "cli-login", "name": "Log in from the terminal", "type": "terminal",
                 "args": ["login"], "env": {"LOGIN_MODE": "device"}},
            ],
        });
        let text = format!(
            "record got.jsonl\n\
             expect initialize\n\
             respond {initialize}\n\
             expect session/new\n\
             respond-error -32000 \"log in first\"\n\
             expect authenticate\n\
             expect $/cancel_request\n\
             respond-to 3 {{}}\n\
             expect authenticate\n\
             respond-error-to 4 -32000 \"browser login timed out\"\n\
             expect authenticate\n\
             respond {{}}\n\
             expect session/new\n\
             respond {{\"sessionId\":\"s1\"}}\n\
             args login\n\
             record-env env.txt\n\
             exit 0\n"
        );
        let script = parse(&text).unwrap_or_else(|bad| panic!("{bad}"));
        let steps = script.steps_for(&[]).expect("the agent's steps");
        assert_eq!(steps.len(), 14, "{steps:?}");
        assert_eq!(
            steps[2],
            Step::Respond {
                result: initialize
            }
        );
        assert_eq!(
            steps[6],
            Step::Expect {
                method: "$/cancel_request".into()
            }
        );
        assert_eq!(
            steps[7],
            Step::RespondTo {
                id: json!(3),
                result: json!({})
            }
        );
        assert_eq!(
            steps[9],
            Step::RespondErrorTo {
                id: json!(4),
                code: -32000,
                message: "browser login timed out".into(),
                data: None
            }
        );
        assert_eq!(
            script.steps_for(&["login".to_owned()]),
            Some(
                &[
                    Step::RecordEnv {
                        path: "env.txt".into()
                    },
                    Step::Exit { code: 0 },
                ][..]
            )
        );
    }

    #[test]
    fn comments_and_blank_lines_are_skipped_and_steps_keep_their_order() {
        let script = "# a fake agent\n\nrecord got.jsonl\n  expect initialize\n\
                      respond {\"protocolVersion\":1}\r\nexit 0\n";
        assert_eq!(
            steps(script),
            Ok(vec![
                Step::Record {
                    path: "got.jsonl".into()
                },
                Step::Expect {
                    method: "initialize".into()
                },
                Step::Respond {
                    result: json!({"protocolVersion": 1})
                },
                Step::Exit { code: 0 },
            ])
        );
    }

    // --- bad scripts ------------------------------------------------------

    #[test]
    fn an_unknown_step_is_refused_with_its_line() {
        assert_eq!(
            problem("expect initialize\n\nsleep 5"),
            BadScript {
                line: 3,
                problem: Problem::UnknownStep {
                    word: "sleep".into()
                }
            }
        );
        assert_eq!(
            problem("sleep 5").to_string(),
            "line 1: \"sleep\" isn't a step"
        );
    }

    #[test]
    fn a_step_without_its_argument_is_refused() {
        for (text, step, what) in [
            ("record", "record", "a file"),
            ("expect", "expect", "a method"),
            ("send", "send", "a JSON value"),
            ("wait-file  ", "wait-file", "a file"),
            ("exit", "exit", "a status"),
        ] {
            assert_eq!(
                problem(text).problem,
                Problem::Missing { step, what },
                "{text}"
            );
        }
        let missing = |text: &str| {
            parse(&format!("expect x\n{text}"))
                .expect_err("bad")
                .problem
        };
        assert_eq!(
            missing("respond"),
            Problem::Missing {
                step: "respond",
                what: "a JSON result"
            }
        );
        assert_eq!(
            missing("respond-error"),
            Problem::Missing {
                step: "respond-error",
                what: "a code"
            }
        );
        assert_eq!(
            missing("respond-error -32000"),
            Problem::Missing {
                step: "respond-error",
                what: "a message"
            }
        );
    }

    #[test]
    fn json_that_doesnt_parse_is_refused() {
        assert!(matches!(
            problem("send {\"jsonrpc\":").problem,
            Problem::BadJson { step: "send", .. }
        ));
        assert!(matches!(
            problem("send {} {}").problem,
            Problem::BadJson { step: "send", .. }
        ));
        let bad = |text: &str| parse(&format!("expect x\n{text}")).expect_err("bad");
        assert!(matches!(
            bad("respond {nope}").problem,
            Problem::BadJson {
                step: "respond",
                ..
            }
        ));
        assert!(matches!(
            bad(r#"respond-error -32022 "unterminated"#).problem,
            Problem::BadJson {
                step: "respond-error",
                ..
            }
        ));
        assert!(matches!(
            bad(r#"respond-error -32022 "message" {"data":"#).problem,
            Problem::BadJson {
                step: "respond-error",
                ..
            }
        ));
        assert_eq!(bad("respond {nope}").line, 2);
    }

    #[test]
    fn a_code_that_isnt_a_number_is_refused() {
        assert_eq!(
            problem("exit one").problem,
            Problem::BadCode {
                step: "exit",
                text: "one".into()
            }
        );
        assert_eq!(
            problem("exit 4294967296").problem,
            Problem::BadCode {
                step: "exit",
                text: "4294967296".into()
            }
        );
        let bad = parse("expect x\nrespond-error -32k0 oops").expect_err("bad");
        assert_eq!(
            bad.problem,
            Problem::BadCode {
                step: "respond-error",
                text: "-32k0".into()
            }
        );
    }

    #[test]
    fn a_response_before_any_expect_is_refused() {
        assert_eq!(
            problem("send {}\nrespond {}"),
            BadScript {
                line: 2,
                problem: Problem::NoRequest { step: "respond" }
            }
        );
        assert_eq!(
            problem("respond-error -1 no").problem,
            Problem::NoRequest {
                step: "respond-error"
            }
        );
    }

    #[test]
    fn parsing_never_panics_on_arbitrary_text() {
        let words = [
            "record",
            "expect",
            "send",
            "send-raw",
            "respond",
            "respond-error",
            "respond-to",
            "respond-error-to",
            "stderr",
            "wait-file",
            "record-env",
            "args",
            "exit",
            "\"",
            "{",
            "}",
            "-32022",
            "é",
            "\t",
            "\r",
            "#",
            "[1",
            "null",
        ];
        let mut seed: u64 = 0x5c41_97f0_0dd5_eed5;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        for _ in 0..2000 {
            let mut text = String::new();
            for _ in 0..next(8) {
                for _ in 0..next(5) {
                    text.push_str(words[next(words.len())]);
                    text.push(if next(3) == 0 { '\n' } else { ' ' });
                }
            }
            let _ = parse(&text).map_err(|bad| bad.to_string());
        }
    }

    // --- what the player reads and writes ---------------------------------

    #[test]
    fn a_received_line_gives_its_method_and_id() {
        let request = br#"{"jsonrpc":"2.0","id":3,"method":"session/prompt","params":{}}"#;
        assert_eq!(
            Received::parse(request),
            Some(Received {
                method: Some("session/prompt".into()),
                id: Some(json!(3)),
                session: None,
                server: None,
            })
        );
        let notification = br#"{"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":"b"}}"#;
        assert_eq!(
            Received::parse(notification),
            Some(Received {
                method: Some("session/cancel".into()),
                id: None,
                session: Some("b".into()),
                server: None,
            })
        );
        let answer = br#"{"jsonrpc":"2.0","id":"p1","result":{}}"#;
        assert_eq!(
            Received::parse(answer),
            Some(Received {
                method: None,
                id: Some(json!("p1")),
                session: None,
                server: None,
            })
        );
        assert_eq!(Received::parse(b"not json"), None);
        assert_eq!(Received::parse(b"[1,2]"), None);
    }

    /// OpenSpec change `agents-mcp-server`, task 6.1: a message that opens
    /// a conversation gives the MCP server it names, with its arguments and
    /// its variables; any other message gives none, whatever its params.
    #[test]
    fn a_message_that_opens_a_conversation_gives_its_mcp_server() {
        let server = json!([{"name": "brindle-0a1b2c3d", "command": "/h/brindle-remote", "args": ["mcp"],
            "env": [{"name": "BRINDLE_TOOLS_ENDPOINT", "value": "/r/tools.sock"}, {"name": "BRINDLE_TOOLS_TOKEN", "value": "abc"}]}]);
        let expected = McpServer {
            name: "brindle-0a1b2c3d".into(),
            command: "/h/brindle-remote".into(),
            args: vec!["mcp".into()],
            env: vec![
                ("BRINDLE_TOOLS_ENDPOINT".into(), "/r/tools.sock".into()),
                ("BRINDLE_TOOLS_TOKEN".into(), "abc".into()),
            ],
        };
        for method in ["session/new", "session/load", "session/resume"] {
            let line = json!({"jsonrpc": "2.0", "id": 2, "method": method, "params": {"cwd": "/w", "mcpServers": server}});
            let received = Received::parse(line.to_string().as_bytes()).expect("a message");
            assert_eq!(received.server.as_ref(), Some(&expected), "{method}");
        }
        let prompt = json!({"jsonrpc": "2.0", "id": 3, "method": "session/prompt", "params": {"mcpServers": server}});
        assert_eq!(Received::parse(prompt.to_string().as_bytes()).expect("a message").server, None);
        for none in [
            json!({"cwd": "/w"}),
            json!({"mcpServers": []}),
            json!({"mcpServers": [{"name": "x", "type": "http", "url": "http://x"}]}),
        ] {
            let line = json!({"jsonrpc": "2.0", "id": 2, "method": "session/new", "params": none});
            assert_eq!(Received::parse(line.to_string().as_bytes()).expect("a message").server, None, "{none}");
        }
    }

    /// Task 6.2: a `send` names its MCP server where the script writes the
    /// placeholder, once a conversation has given one.
    #[test]
    fn a_send_names_the_server_the_conversation_gave() {
        let server = McpServer { name: "brindle-0a1b2c3d".into(), command: "/h/b".into(), args: Vec::new(), env: Vec::new() };
        let line = r#"{"name":"mcp__<mcp-server>__send_files","again":"<mcp-server>"}"#;
        assert_eq!(
            with_server(line, Some(&server)),
            r#"{"name":"mcp__brindle-0a1b2c3d__send_files","again":"brindle-0a1b2c3d"}"#
        );
        assert_eq!(with_server(line, None), line);
        assert_eq!(with_server("{}", Some(&server)), "{}");
    }

    /// Task 6.1: `mcp-call` names a tool and its arguments, an object by
    /// default; `record-mcp` a file.
    #[test]
    fn mcp_call_names_a_tool_and_its_arguments() {
        assert_eq!(
            one(r#"mcp-call send_files {"files":["a.png"],"caption":"Here"}"#),
            Step::McpCall { tool: "send_files".into(), arguments: json!({"files": ["a.png"], "caption": "Here"}) }
        );
        assert_eq!(one("mcp-call send_files"), Step::McpCall { tool: "send_files".into(), arguments: json!({}) });
        assert_eq!(one("mcp-start"), Step::McpStart);
        assert_eq!(
            problem("mcp-call").problem,
            Problem::Missing { step: "mcp-call", what: "a tool" }
        );
        assert!(matches!(problem("mcp-call send_files {nope").problem, Problem::BadJson { step: "mcp-call", .. }));
        assert_eq!(one("record-mcp /tmp/case/mcp.jsonl"), Step::RecordMcp { path: "/tmp/case/mcp.jsonl".into() });
        assert_eq!(problem("record-mcp").problem, Problem::Missing { step: "record-mcp", what: "a file" });
    }

    /// Task 6.1: the lines a client says to an MCP server are one JSON
    /// value each, and an answer is found by its id, never a request's.
    #[test]
    fn the_mcp_clients_lines_are_whole_and_its_answers_are_found_by_id() {
        for line in [mcp_initialize_line(), mcp_initialized_line(), mcp_call_line(7, "send_files", &json!({"files": ["a"]}))] {
            assert!(line.ends_with('\n') && line.matches('\n').count() == 1, "{line:?}");
            serde_json::from_str::<Value>(&line).expect("JSON");
        }
        let call: Value = serde_json::from_str(&mcp_call_line(7, "send_files", &json!({"files": ["a"]}))).unwrap();
        assert_eq!(call["params"], json!({"name": "send_files", "arguments": {"files": ["a"]}}));
        assert!(mcp_answers(r#"{"jsonrpc":"2.0","id":7,"result":{}}"#, 7));
        assert!(!mcp_answers(r#"{"jsonrpc":"2.0","id":8,"result":{}}"#, 7));
        assert!(!mcp_answers(r#"{"jsonrpc":"2.0","id":7,"method":"ping"}"#, 7), "a request of the server's");
        assert!(!mcp_answers("not json", 7));
    }

    /// OpenSpec change `agents-shared-process`, task 4.1: a message is in a
    /// session when its method and its `params.sessionId` both match.
    #[test]
    fn a_received_message_is_in_the_session_its_params_name() {
        let parsed = |line: &[u8]| Received::parse(line).expect("a message");
        let prompt = parsed(br#"{"jsonrpc":"2.0","id":4294967298,"method":"session/prompt","params":{"sessionId":"a","prompt":[]}}"#);
        assert!(prompt.is_in("a", "session/prompt"));
        assert!(!prompt.is_in("b", "session/prompt"));
        assert!(!prompt.is_in("a", "session/cancel"));
        let new = parsed(br#"{"jsonrpc":"2.0","id":1,"method":"session/new","params":{"cwd":"/w"}}"#);
        assert!(!new.is_in("a", "session/new"));
        let odd = parsed(br#"{"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":7}}"#);
        assert_eq!(odd.session, None);
    }

    /// Task 4.1: `expect-in` names a session and a method, `respond-in` a
    /// session and a result; a `respond-in` needs an `expect-in` of its
    /// session before it in its section.
    #[test]
    fn expect_in_and_respond_in_name_their_session() {
        let steps = steps("expect-in a session/prompt\nrespond-in a {\"stopReason\":\"end_turn\"}")
            .unwrap_or_else(|bad| panic!("{bad}"));
        assert_eq!(
            steps,
            vec![
                Step::ExpectIn {
                    session: "a".into(),
                    method: "session/prompt".into(),
                },
                Step::RespondIn {
                    session: "a".into(),
                    result: json!({"stopReason": "end_turn"}),
                },
            ]
        );
        // An `expect-in` lets a plain `respond` answer it too.
        assert!(steps_ok("expect-in a session/prompt\nrespond {}"));
        assert_eq!(
            problem("expect-in a session/prompt\nrespond-in b {}"),
            BadScript {
                line: 2,
                problem: Problem::NoRequestIn { session: "b".into() },
            }
        );
        assert_eq!(
            problem("expect-in a session/prompt\nargs login\nrespond-in a {}").problem,
            Problem::NoRequestIn { session: "a".into() }
        );
        assert_eq!(
            problem("expect-in a session/prompt\nagain\nrespond-in a {}").problem,
            Problem::NoRequestIn { session: "a".into() }
        );
        assert_eq!(
            problem("expect-in a").problem,
            Problem::Missing { step: "expect-in", what: "a method" }
        );
        assert_eq!(
            problem("expect-in").problem,
            Problem::Missing { step: "expect-in", what: "a session" }
        );
        assert_eq!(
            problem("expect-in a session/new\nrespond-in a").problem,
            Problem::Missing { step: "respond-in", what: "a JSON result" }
        );
        assert!(matches!(
            problem("expect-in a session/new\nrespond-in a {oops").problem,
            Problem::BadJson { step: "respond-in", .. }
        ));
        assert_eq!(
            problem("respond-in a {}").to_string(),
            "line 1: respond-in a comes before any expect-in a, so there is no request to answer"
        );
    }

    fn steps_ok(text: &str) -> bool {
        steps(text).is_ok()
    }

    #[test]
    fn only_a_response_with_its_id_answers_a_request() {
        let parsed = |line: &[u8]| Received::parse(line).expect("a message");
        let answer = parsed(br#"{"jsonrpc":"2.0","id":"p1","result":{}}"#);
        assert!(answer.answers(&json!("p1")));
        assert!(!answer.answers(&json!("p2")));
        assert!(!answer.answers(&json!(1)), "an id's type counts");
        let error = parsed(br#"{"jsonrpc":"2.0","id":4,"error":{"code":-32601,"message":"x"}}"#);
        assert!(error.answers(&json!(4)));
        let request = parsed(br#"{"jsonrpc":"2.0","id":"p1","method":"session/prompt"}"#);
        assert!(!request.answers(&json!("p1")), "a request isn't a response");
    }

    #[test]
    fn a_result_line_answers_the_id_as_sent() {
        assert_eq!(
            result_line(&json!("p1"), &json!({"stopReason": "end_turn"})),
            "{\"jsonrpc\":\"2.0\",\"id\":\"p1\",\"result\":{\"stopReason\":\"end_turn\"}}\n"
        );
    }

    #[test]
    fn an_error_line_carries_data_only_when_given() {
        assert_eq!(
            error_line(&json!(1), -32000, "run login", None),
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":{\"code\":-32000,\"message\":\"run login\"}}\n"
        );
        let data = json!({"requested": 1, "supported": [2]});
        let line = error_line(&json!(1), -32022, "unsupported", Some(&data));
        let value: Value = serde_json::from_str(&line).expect("JSON");
        assert_eq!(value["error"]["data"], data);
        assert!(line.ends_with('\n'));
    }
}
