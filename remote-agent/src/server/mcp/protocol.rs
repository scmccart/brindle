//! What Brindle's MCP server says to the agent that started it (OpenSpec
//! change `agents-mcp-server`, design decisions 6 and 7): one line in, at
//! most one line out, and the calls of its one tool that wait their turn.
//!
//! The agent writes the lines, so each is judged as hostile:
//!
//! - **Nothing it sends ends the server or makes it panic.** A line that
//!   isn't JSON, isn't a message, is over [`MAX_LINE`], or nests past what
//!   the parser follows gets an error, and the next one is read.
//! - **What is kept is bounded:** at most [`MAX_WAITING`] calls, each within
//!   the tool protocol's bounds, and ids of at most [`MAX_ID`] bytes.
//! - **Every answer is one line of JSON**, and only a request gets one.
//!
//! Two kinds of client are served, as MCP's versioning page allows. One
//! that begins with `initialize` ([`LEGACY`]) is served once it has. One
//! that names its revision in each request's `_meta` ([`MODERN`]) needs no
//! beginning. A server is one process with one client, so an `initialize`
//! is the only thing remembered of what came before.
//!
//! A call that can't be made is a result with `isError`, which the model
//! reads and can correct. A request that is wrong as a message is a
//! JSON-RPC error, which only the client reads.
//!
//! A whole pure module (`fcis` R1–R3; `PURE_MODULES`): `mcp.rs` reads the
//! lines, asks the core, and writes the answers.

use std::collections::VecDeque;

use brindle_remote_protocol::serde_json::{self, Map, Number, Value, json};
use brindle_remote_protocol::tools::{BadSend, FileAnswer, MAX_SEND_CAPTION, MAX_SEND_FILES, ToolSend};
use brindle_transcript::SentPath;

use crate::acp::reduce::TOOL;

/// The longest line taken, without its line end.
pub const MAX_LINE: usize = 1024 * 1024;

/// The most calls that wait while another is made.
pub const MAX_WAITING: usize = 32;

/// The longest text a request's id may be: it is sent back.
const MAX_ID: usize = 1024;

/// The most of a revision nobody knows that is sent back.
const MAX_REVISION: usize = 64;

/// The revision whose clients name it in each request.
const MODERN: &str = "2026-07-28";

/// The revisions whose clients begin with `initialize`, newest first. A
/// client that asks for another there gets the newest, as they say.
const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// The keys of a request's and a result's `_meta` in [`MODERN`].
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const SERVER_KEY: &str = "io.modelcontextprotocol/serverInfo";

/// How long a client may keep the list of tools: it never changes.
const KEPT_FOR_MS: u64 = 60 * 60 * 1000;

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const UNSUPPORTED_VERSION: i64 = -32022;

/// What Claude has of the server from the start (decision 7).
const INSTRUCTIONS: &str = "The user is talking to you in Brindle. When you make a file they want to see, such as a \
    screenshot, a chart, or a report, call send_files to show it in the conversation as well as naming its path.";

const DESCRIPTION: &str = "Show files to the user in the Brindle window they are talking to you in. Images appear \
    as pictures; each other file appears as a link that shows it in the user's file manager. Use it when a file is the result the user wants to see, such as a \
    screenshot, a chart, or a report, not for files you only edited. If you also have a SendUserFile tool, call both: \
    SendUserFile reaches the user's phone, and this tool reaches the Brindle window, which doesn't show \
    SendUserFile's files. Paths are on the machine you are running on.";

/// What an agent is told when the core can't be asked, or says something
/// this build doesn't understand.
pub const NOT_NOW: &str = "Brindle can't show files right now";

/// The same when the core may have taken the files before it went.
pub const UNSURE: &str = "Brindle didn't answer, so the files may or may not be shown";

/// What the agent wrote to the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line {
    /// A line of at most [`MAX_LINE`] bytes, without its line end.
    Text(Vec<u8>),
    /// One that was longer, which nothing was kept of.
    TooLong,
}

/// A request's id, sent back as it came.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Id {
    Number(Number),
    Text(String),
}

impl Id {
    /// `value` as an id: a whole number, or a text of at most [`MAX_ID`]
    /// bytes. MCP allows no `null`.
    fn read(value: &Value) -> Option<Self> {
        match value {
            Value::Number(number) if number.is_i64() || number.is_u64() => Some(Self::Number(number.clone())),
            Value::String(text) if text.len() <= MAX_ID => Some(Self::Text(text.clone())),
            Value::Number(_) | Value::String(_) | Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => {
                None
            }
        }
    }

    fn value(&self) -> Value {
        match self {
            Self::Number(number) => Value::Number(number.clone()),
            Self::Text(text) => Value::String(text.clone()),
        }
    }
}

/// Which kind of client made a request, and so what its answer holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Era {
    Legacy,
    Modern,
}

/// A call of the tool, taken and not answered yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    id: Id,
    era: Era,
    files: Vec<String>,
    caption: Option<String>,
}

impl Call {
    /// It as the core is asked, under the number `call`.
    pub fn send(&self, call: u64) -> Result<ToolSend, BadSend> {
        ToolSend::new(call, self.files.clone(), self.caption.clone())
    }
}

/// What came of a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The core's answer for each file.
    Told(Vec<FileAnswer>),
    /// Why it was made in vain, for the agent.
    Failed(String),
}

/// The call being made.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Running {
    id: Id,
    cancelled: bool,
}

/// The server's side of the conversation with its one client.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Server {
    /// The client began with `initialize`.
    begun: bool,
    waiting: VecDeque<Call>,
    running: Option<Running>,
}

/// A request that isn't answered with a result: its code, its message and
/// its data.
struct Refused {
    code: i64,
    message: String,
    data: Option<Value>,
}

impl Refused {
    fn new(code: i64, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), data: None }
    }
}

/// What a request comes to.
enum Taken {
    Result(Map<String, Value>),
    /// A call, answered once it was made.
    Call { files: Vec<String>, caption: Option<String> },
    /// A call refused before it is made, in words the model reads.
    Failed(String),
}

impl Server {
    /// Takes `line`. Gives the line to answer it with now, if any: a call is
    /// answered by [`Server::answer`], and a notification never.
    pub fn heard(&mut self, line: &Line) -> Option<String> {
        let text = match line {
            Line::TooLong => {
                let refused = Refused::new(INVALID_REQUEST, format!("a message is at most {MAX_LINE} bytes"));
                return Some(error(None, refused));
            }
            Line::Text(text) => text,
        };
        if text.iter().all(u8::is_ascii_whitespace) {
            return None;
        }
        // The parser follows 128 levels, and gives an error past them.
        let Ok(message) = serde_json::from_slice::<Value>(text) else {
            return Some(error(None, Refused::new(PARSE_ERROR, "that line isn't JSON this server can read")));
        };
        let Value::Object(message) = message else {
            // A batch too: MCP has none since 2025-06-18.
            return Some(error(None, Refused::new(INVALID_REQUEST, "a line holds one message, a JSON object")));
        };
        self.message(&message)
    }

    fn message(&mut self, message: &Map<String, Value>) -> Option<String> {
        let Some(Value::String(method)) = message.get("method") else {
            // This server asks nothing, so an answer is to nothing.
            let answers = !message.contains_key("method") && (message.contains_key("result") || message.contains_key("error"));
            let id = message.get("id").and_then(Id::read);
            return (!answers).then(|| error(id.as_ref(), Refused::new(INVALID_REQUEST, "a request has a method")));
        };
        let Some(id) = message.get("id") else {
            if method == "notifications/cancelled" {
                self.cancelled(message.get("params"));
            }
            return None;
        };
        let Some(id) = Id::read(id) else {
            let refused = format!("a request's id is a whole number or a text of at most {MAX_ID} bytes");
            return Some(error(None, Refused::new(INVALID_REQUEST, refused)));
        };
        if self.unanswered(&id) {
            // Not with the id: the client would take it for the other's
            // answer.
            return Some(error(None, Refused::new(INVALID_REQUEST, "that id is of a call that isn't answered yet")));
        }
        if message.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return Some(error(Some(&id), Refused::new(INVALID_REQUEST, "a request is JSON-RPC 2.0")));
        }
        let taken = params(message.get("params")).and_then(|params| {
            let era = era(params)?;
            self.request(method, params, era).map(|taken| (era, taken))
        });
        match taken {
            Err(refused) => Some(error(Some(&id), refused)),
            Ok((era, Taken::Result(body))) => Some(result(&id, era, body)),
            Ok((era, Taken::Failed(why))) => Some(result(&id, era, said(why, true))),
            Ok((era, Taken::Call { .. })) if self.waiting.len() >= MAX_WAITING => {
                let why = format!("{MAX_WAITING} calls are waiting already; call again once they are answered");
                Some(result(&id, era, said(why, true)))
            }
            Ok((era, Taken::Call { files, caption })) => {
                self.waiting.push_back(Call { id, era, files, caption });
                None
            }
        }
    }

    /// What the request `method` with `params` comes to, `era` being its
    /// client's.
    fn request(&mut self, method: &str, params: Option<&Map<String, Value>>, era: Era) -> Result<Taken, Refused> {
        let kept = |mut body: Map<String, Value>| {
            if era == Era::Modern {
                body.insert("ttlMs".into(), json!(KEPT_FOR_MS));
                body.insert("cacheScope".into(), json!("public"));
            }
            Taken::Result(body)
        };
        match method {
            "ping" => Ok(Taken::Result(Map::new())),
            "initialize" => {
                let Some(asked) = params.and_then(|params| params.get("protocolVersion")).and_then(Value::as_str) else {
                    return Err(Refused::new(INVALID_PARAMS, "`initialize` names a `protocolVersion`"));
                };
                self.begun = true;
                let version = LEGACY.into_iter().find(|version| *version == asked).unwrap_or(LEGACY[0]);
                Ok(Taken::Result(object([
                    ("protocolVersion", json!(version)),
                    ("capabilities", json!({"tools": {}})),
                    ("serverInfo", server_info()),
                    ("instructions", json!(INSTRUCTIONS)),
                ])))
            }
            "server/discover" if era == Era::Modern => Ok(kept(object([
                ("supportedVersions", supported()),
                ("capabilities", json!({"tools": {}})),
                ("instructions", json!(INSTRUCTIONS)),
            ]))),
            "server/discover" => Err(Refused::new(INVALID_PARAMS, format!("`_meta` names no `{VERSION_KEY}`"))),
            "tools/list" | "tools/call" if era == Era::Legacy && !self.begun => {
                let refused = format!("`initialize` comes first, or `{VERSION_KEY}` in the request's `_meta`");
                Err(Refused::new(INVALID_REQUEST, refused))
            }
            "tools/list" => Ok(kept(object([("tools", json!([tool()]))]))),
            "tools/call" => {
                if params.and_then(|params| params.get("name")).and_then(Value::as_str) != Some(TOOL) {
                    return Err(Refused::new(INVALID_PARAMS, format!("the one tool here is `{TOOL}`")));
                }
                Ok(call(params.and_then(|params| params.get("arguments"))))
            }
            _ => Err(Refused::new(METHOD_NOT_FOUND, "this server has no such method")),
        }
    }

    /// Whether a call waits to be made.
    pub fn has_calls(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// The next call to make, in the order they came. It is the running one
    /// until it is answered.
    pub fn next_call(&mut self) -> Option<Call> {
        let call = self.waiting.pop_front()?;
        self.running = Some(Running { id: call.id.clone(), cancelled: false });
        Some(call)
    }

    /// Whether the agent cancelled the call being made.
    pub fn is_cancelled(&self) -> bool {
        self.running.as_ref().is_some_and(|running| running.cancelled)
    }

    /// The line that answers `call`, which came to `outcome`: none when it
    /// was cancelled, as MCP wants.
    pub fn answer(&mut self, call: &Call, outcome: Outcome) -> Option<String> {
        let running = self.running.take();
        if running.is_some_and(|running| running.cancelled) {
            return None;
        }
        let body = match outcome {
            Outcome::Told(answers) if answers.len() == call.files.len() => {
                let lines: Vec<String> = call.files.iter().zip(&answers).map(|(path, answer)| told(path, *answer)).collect();
                said(lines.join("\n"), !answers.iter().any(|answer| answer.is_shown()))
            }
            // The core answered for other files than these.
            Outcome::Told(_) => said(UNSURE.into(), true),
            Outcome::Failed(why) => said(why, true),
        };
        Some(result(&call.id, call.era, body))
    }

    fn unanswered(&self, id: &Id) -> bool {
        self.running.as_ref().is_some_and(|running| running.id == *id) || self.waiting.iter().any(|call| call.id == *id)
    }

    /// `notifications/cancelled`: a call still waiting is never made, and
    /// one being made isn't answered. Anything else is ignored.
    fn cancelled(&mut self, params: Option<&Value>) {
        let Some(id) = params.and_then(|params| params.get("requestId")).and_then(Id::read) else {
            return;
        };
        self.waiting.retain(|call| call.id != id);
        if let Some(running) = &mut self.running
            && running.id == id
        {
            running.cancelled = true;
        }
    }
}

/// A request's `params`, which may be left out.
fn params(params: Option<&Value>) -> Result<Option<&Map<String, Value>>, Refused> {
    match params {
        None => Ok(None),
        Some(Value::Object(params)) => Ok(Some(params)),
        Some(Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_)) => {
            Err(Refused::new(INVALID_PARAMS, "`params` is an object"))
        }
    }
}

/// Which kind of client sends requests with `params`: a revision in their
/// `_meta` says so, and is refused when it is none of these.
fn era(params: Option<&Map<String, Value>>) -> Result<Era, Refused> {
    let Some(meta) = params.and_then(|params| params.get("_meta")) else {
        return Ok(Era::Legacy);
    };
    let Some(version) = meta.get(VERSION_KEY) else {
        return Ok(Era::Legacy);
    };
    let Some(version) = version.as_str() else {
        return Err(Refused::new(INVALID_PARAMS, format!("`{VERSION_KEY}` is a text")));
    };
    if version != MODERN {
        let requested = &version[..version.floor_char_boundary(MAX_REVISION)];
        return Err(Refused {
            code: UNSUPPORTED_VERSION,
            message: "Unsupported protocol version".into(),
            data: Some(json!({"supported": supported(), "requested": requested})),
        });
    }
    if !meta.get(CAPABILITIES_KEY).is_some_and(Value::is_object) {
        return Err(Refused::new(INVALID_PARAMS, format!("`_meta` names no `{CAPABILITIES_KEY}`")));
    }
    Ok(Era::Modern)
}

/// The revision a request may name, then those `initialize` may.
fn supported() -> Value {
    std::iter::once(MODERN).chain(LEGACY).collect()
}

fn server_info() -> Value {
    json!({"name": "brindle", "version": env!("CARGO_PKG_VERSION")})
}

fn tool() -> Value {
    json!({
        "name": TOOL,
        "description": DESCRIPTION,
        "inputSchema": {
            "type": "object",
            "properties": {
                "files": {"type": "array", "items": {"type": "string"}, "minItems": 1, "maxItems": MAX_SEND_FILES,
                          "description": "The files' paths, absolute or in the conversation's directory."},
                "caption": {"type": "string", "description": "A short text to show with them."},
            },
            "required": ["files"],
        },
        "annotations": {"readOnlyHint": true, "openWorldHint": false},
        "_meta": {"anthropic/alwaysLoad": true},
    })
}

/// A call with `arguments`, or what is wrong with them.
fn call(arguments: Option<&Value>) -> Taken {
    let list = || Taken::Failed(format!("`files` is a list of 1 to {MAX_SEND_FILES} paths, each a text"));
    let Some(Value::Array(files)) = arguments.and_then(|arguments| arguments.get("files")) else {
        return list();
    };
    if files.is_empty() || files.len() > MAX_SEND_FILES {
        return Taken::Failed(BadSend::FileCount { count: files.len() }.to_string());
    }
    let Some(files) = files.iter().map(|path| path.as_str().map(str::to_owned)).collect::<Option<Vec<String>>>() else {
        return list();
    };
    let caption = match arguments.and_then(|arguments| arguments.get("caption")) {
        None | Some(Value::Null) => None,
        Some(Value::String(caption)) => Some(caption[..caption.floor_char_boundary(MAX_SEND_CAPTION)].to_owned()),
        Some(Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_)) => {
            return Taken::Failed("`caption` is a text".into());
        }
    };
    // The tool protocol's own bounds; the number is the shell's to give.
    match ToolSend::new(0, files, caption) {
        Ok(send) => Taken::Call { files: send.files().to_vec(), caption: send.caption().map(str::to_owned) },
        Err(bad) => Taken::Failed(bad.to_string()),
    }
}

/// The line that says what became of the file `path`, by its name alone.
fn told(path: &str, answer: FileAnswer) -> String {
    let name = SentPath::new(path).name;
    let link = |why: &str| format!("Shown: {name} (as a link: {why})");
    match answer {
        FileAnswer::Shown => format!("Shown: {name}"),
        FileAnswer::LinkTooLarge => link("over 50 MiB"),
        FileAnswer::LinkPixels => link("over 50 megapixels"),
        FileAnswer::LinkNoSize => link("its dimensions can't be read"),
        FileAnswer::LinkNoRoom => link("no room is left for a copy of it"),
        FileAnswer::LinkTooSlow => link("copying it took too long"),
        FileAnswer::LinkFailed => link("it couldn't be copied"),
        FileAnswer::NotFound => format!("Not shown: {name} (not found, or not a readable file)"),
        FileAnswer::Network => format!("Not shown: {name} (a file on another computer can't be sent)"),
        FileAnswer::TooSlow => format!("Not shown: {name} (looking at it took too long)"),
        FileAnswer::Hidden => {
            format!("Not shown: {name} (its path has a hidden or control character, so it wasn't looked for)")
        }
    }
}

/// A `tools/call` result of `text`.
fn said(text: String, failed: bool) -> Map<String, Value> {
    object([("content", json!([{"type": "text", "text": text}])), ("isError", json!(failed))])
}

fn object<const N: usize>(fields: [(&str, Value); N]) -> Map<String, Value> {
    fields.into_iter().map(|(key, value)| (key.to_owned(), value)).collect()
}

fn result(id: &Id, era: Era, mut body: Map<String, Value>) -> String {
    if era == Era::Modern {
        body.insert("resultType".into(), json!("complete"));
        body.insert("_meta".into(), Value::Object(object([(SERVER_KEY, server_info())])));
    }
    json!({"jsonrpc": "2.0", "id": id.value(), "result": body}).to_string()
}

/// An error's line; `None` for a message whose id couldn't be read, which
/// JSON-RPC answers with `null`.
fn error(id: Option<&Id>, refused: Refused) -> String {
    let Refused { code, message, data } = refused;
    let mut error = object([("code", json!(code)), ("message", json!(message))]);
    if let Some(data) = data {
        error.insert("data".into(), data);
    }
    json!({"jsonrpc": "2.0", "id": id.map_or(Value::Null, Id::value), "error": error}).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(line: impl ToString) -> Line {
        Line::Text(line.to_string().into_bytes())
    }

    /// The answer to `message`, which must be one line of JSON.
    fn ask(server: &mut Server, message: Value) -> Option<Value> {
        server.heard(&text(message)).map(|answer| read(&answer))
    }

    fn read(answer: &str) -> Value {
        assert!(!answer.contains(['\n', '\r']), "one line: {answer}");
        serde_json::from_str(answer).unwrap()
    }

    fn request(id: u64, method: &str, params: Value) -> Value {
        json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
    }

    /// [`request`] from a client that names its revision each time.
    fn modern(id: u64, method: &str, mut params: Value) -> Value {
        params["_meta"] = json!({VERSION_KEY: MODERN, CAPABILITIES_KEY: {}});
        request(id, method, params)
    }

    fn sending(files: Value) -> Value {
        json!({"name": "send_files", "arguments": {"files": files}})
    }

    /// A server whose client has initialized it.
    fn begun() -> Server {
        let mut server = Server::default();
        ask(&mut server, request(0, "initialize", json!({"protocolVersion": "2025-06-18"}))).unwrap();
        server
    }

    fn code(answer: Option<Value>) -> (i64, Value) {
        let answer = answer.expect("an answer");
        assert!(answer["error"]["message"].is_string() && answer.get("result").is_none(), "{answer}");
        (answer["error"]["code"].as_i64().unwrap(), answer["id"].clone())
    }

    /// The text of a tool's failed result.
    fn failed(answer: Option<Value>) -> String {
        let answer = answer.expect("an answer");
        assert_eq!(answer["result"]["isError"], true, "{answer}");
        answer["result"]["content"][0]["text"].as_str().unwrap().to_owned()
    }

    #[test]
    fn a_client_that_initializes_is_answered_in_its_revision() {
        for version in LEGACY {
            let mut server = Server::default();
            let hello = request(1, "initialize", json!({"protocolVersion": version, "capabilities": {}, "clientInfo": {}}));
            let answer = ask(&mut server, hello).unwrap();
            assert_eq!((&answer["id"], &answer["jsonrpc"]), (&json!(1), &json!("2.0")));
            let result = &answer["result"];
            assert_eq!(result["protocolVersion"], version);
            assert_eq!(result["capabilities"], json!({"tools": {}}));
            assert_eq!(result["serverInfo"]["name"], "brindle");
            assert_eq!(result["instructions"], INSTRUCTIONS);
            assert!(result.get("resultType").is_none(), "only the newer revision has it");
            assert_eq!(ask(&mut server, json!({"jsonrpc": "2.0", "method": "notifications/initialized"})), None);
            let tools = ask(&mut server, request(2, "tools/list", json!({}))).unwrap();
            let tools = tools["result"]["tools"].as_array().unwrap();
            assert_eq!(tools.len(), 1);
            assert_eq!(tools[0]["name"], "send_files");
        }
        // One this server has never heard of, and the one that has no
        // `initialize`, get the newest that has.
        for version in ["2099-01-01", MODERN, ""] {
            let answer = ask(&mut Server::default(), request(1, "initialize", json!({"protocolVersion": version})));
            assert_eq!(answer.unwrap()["result"]["protocolVersion"], LEGACY[0]);
        }
        let missing = ask(&mut Server::default(), request(1, "initialize", json!({})));
        assert_eq!(code(missing), (INVALID_PARAMS, json!(1)));
    }

    #[test]
    fn a_client_that_names_its_revision_needs_no_beginning() {
        let mut server = Server::default();
        let answer = ask(&mut server, modern(1, "server/discover", json!({}))).unwrap();
        let result = &answer["result"];
        assert_eq!(result["supportedVersions"], json!([MODERN, "2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"]));
        assert_eq!((&result["capabilities"], &result["instructions"]), (&json!({"tools": {}}), &json!(INSTRUCTIONS)));
        assert_eq!(result["_meta"][SERVER_KEY]["name"], "brindle");
        for result in [result, &ask(&mut server, modern(2, "tools/list", json!({}))).unwrap()["result"]] {
            assert_eq!(result["resultType"], "complete");
            assert_eq!((&result["ttlMs"], &result["cacheScope"]), (&json!(KEPT_FOR_MS), &json!("public")));
        }
        assert_eq!(ask(&mut server, modern(3, "tools/call", sending(json!(["/p/a.png"])))), None);
        let call = server.next_call().unwrap();
        let answer = read(&server.answer(&call, Outcome::Told(vec![FileAnswer::Shown])).unwrap());
        assert_eq!(answer["result"]["resultType"], "complete");
        assert!(!server.begun);
    }

    /// The spec's "An unknown revision", and a request that lacks what the
    /// newer revision requires.
    #[test]
    fn a_revision_nobody_knows_is_refused_with_those_that_are() {
        let mut server = begun();
        let long = "2".repeat(5000);
        for (named, requested) in [("2099-01-01", "2099-01-01"), ("2025-11-25", "2025-11-25"), (&long, &long[..MAX_REVISION])] {
            let mut asked = modern(1, "tools/list", json!({}));
            asked["params"]["_meta"][VERSION_KEY] = json!(named);
            let answer = ask(&mut server, asked).unwrap();
            assert_eq!(answer["error"]["data"]["supported"][0], MODERN);
            assert_eq!(answer["error"]["data"]["requested"], requested);
            assert_eq!(code(Some(answer)), (-32022, json!(1)));
        }
        for meta in [json!({VERSION_KEY: 7, CAPABILITIES_KEY: {}}), json!({VERSION_KEY: MODERN}), json!({VERSION_KEY: MODERN, CAPABILITIES_KEY: 1})] {
            let answer = ask(&mut server, request(1, "tools/list", json!({"_meta": meta})));
            assert_eq!(code(answer), (INVALID_PARAMS, json!(1)));
        }
        assert_eq!(code(ask(&mut server, request(1, "server/discover", json!({})))), (INVALID_PARAMS, json!(1)));
        // `_meta` for another purpose names no revision.
        assert!(ask(&mut server, request(1, "tools/list", json!({"_meta": {"progressToken": 1}}))).unwrap()["result"].is_object());
    }

    #[test]
    fn the_tool_asks_to_be_loaded_and_says_that_it_changes_nothing() {
        let tool = tool();
        assert_eq!(tool["_meta"], json!({"anthropic/alwaysLoad": true}));
        assert_eq!(tool["annotations"], json!({"readOnlyHint": true, "openWorldHint": false}));
        let schema = &tool["inputSchema"];
        assert_eq!((&schema["type"], &schema["required"]), (&json!("object"), &json!(["files"])));
        let files = &schema["properties"]["files"];
        assert_eq!((&files["minItems"], &files["maxItems"]), (&json!(1), &json!(20)));
        let description = tool["description"].as_str().unwrap();
        assert!(description.contains("If you also have a SendUserFile tool, call both"), "{description}");
        assert!(!description.contains("  ") && !INSTRUCTIONS.contains("  "), "the lines are joined with one space");
    }

    #[test]
    fn a_call_is_answered_with_a_line_for_each_file() {
        let mut server = begun();
        let files = json!(["/p/a.png", "C:\\p\\b.txt", "//host/c", "/slow/d", "e\n\u{202e}f"]);
        assert_eq!(ask(&mut server, request(1, "tools/call", sending(files))), None, "not before it is made");
        let call = server.next_call().unwrap();
        let send = call.send(7).unwrap();
        assert_eq!((send.call(), send.files().len(), send.caption()), (7, 5, None));
        let told =
            vec![FileAnswer::Shown, FileAnswer::NotFound, FileAnswer::Network, FileAnswer::TooSlow, FileAnswer::Hidden];
        let answer = read(&server.answer(&call, Outcome::Told(told)).unwrap());
        assert_eq!(answer["id"], 1);
        assert_eq!(answer["result"]["isError"], false, "one of them is shown");
        assert_eq!(
            answer["result"]["content"],
            json!([{"type": "text", "text": "Shown: a.png\n\
                Not shown: b.txt (not found, or not a readable file)\n\
                Not shown: c (a file on another computer can't be sent)\n\
                Not shown: d (looking at it took too long)\n\
                Not shown: e\u{fffd}\u{fffd}f (its path has a hidden or control character, so it wasn't looked for)"}])
        );
    }

    /// `agents-sent-files`, decision 6: an image that isn't a picture is
    /// shown, and the agent is told why it is a link.
    #[test]
    fn an_image_that_isnt_a_picture_is_said_to_be_a_link() {
        let mut server = begun();
        let answers = [
            (FileAnswer::LinkTooLarge, "over 50 MiB"),
            (FileAnswer::LinkPixels, "over 50 megapixels"),
            (FileAnswer::LinkNoSize, "its dimensions can't be read"),
            (FileAnswer::LinkNoRoom, "no room is left for a copy of it"),
            (FileAnswer::LinkTooSlow, "copying it took too long"),
            (FileAnswer::LinkFailed, "it couldn't be copied"),
        ];
        for (answer, why) in answers {
            ask(&mut server, request(1, "tools/call", sending(json!(["/p/map.png"]))));
            let call = server.next_call().unwrap();
            let said = read(&server.answer(&call, Outcome::Told(vec![answer])).unwrap());
            assert_eq!(said["result"]["isError"], false, "it is shown");
            assert_eq!(said["result"]["content"][0]["text"], format!("Shown: map.png (as a link: {why})"));
        }
        let list = ask(&mut server, request(2, "tools/list", json!({}))).unwrap();
        let description = list["result"]["tools"][0]["description"].as_str().unwrap();
        assert!(description.contains("Images appear as pictures; each other file appears as a link that shows it in"));
    }

    #[test]
    fn a_call_with_nothing_shown_or_no_answer_is_a_tool_error() {
        let mut server = begun();
        let mut made = |outcome: Outcome| {
            ask(&mut server, request(1, "tools/call", sending(json!(["/p/a.png"]))));
            let call = server.next_call().unwrap();
            failed(server.answer(&call, outcome).map(|answer| read(&answer)))
        };
        assert_eq!(
            made(Outcome::Told(vec![FileAnswer::NotFound])),
            "Not shown: a.png (not found, or not a readable file)"
        );
        assert_eq!(made(Outcome::Failed(NOT_NOW.into())), NOT_NOW);
        for wrong in [vec![], vec![FileAnswer::Shown; 2]] {
            assert_eq!(made(Outcome::Told(wrong)), UNSURE, "an answer for other files");
        }
    }

    /// The spec's "Wrong arguments": the model can correct each.
    #[test]
    fn wrong_arguments_are_a_tool_error_and_make_no_call() {
        let mut server = begun();
        let list = "`files` is a list of 1 to 20 paths, each a text";
        let long = "p".repeat(4097);
        for (arguments, why) in [
            (json!({"files": []}), "1 to 20 paths are taken, not 0"),
            (json!({"files": vec!["p"; 21]}), "1 to 20 paths are taken, not 21"),
            (json!({"files": [long]}), "a path is at most 4096 bytes, not 4097"),
            (json!({"files": "/p/a.png"}), list),
            (json!({"files": ["/p/a.png", 7]}), list),
            (json!({"files": null}), list),
            (json!({}), list),
            (json!(["/p/a.png"]), list),
            (json!("/p/a.png"), list),
            (json!(null), list),
            (json!({"files": ["/p/a.png"], "caption": 7}), "`caption` is a text"),
        ] {
            let params = json!({"name": "send_files", "arguments": arguments});
            assert_eq!(failed(ask(&mut server, request(1, "tools/call", params))), why);
        }
        assert_eq!(failed(ask(&mut server, request(1, "tools/call", json!({"name": "send_files"})))), list);
        assert_eq!(server.next_call(), None);
        // Another tool is the client's mistake, not the model's.
        for params in [json!({"name": "send_file"}), json!({"name": 7}), json!({})] {
            assert_eq!(code(ask(&mut server, request(1, "tools/call", params))), (INVALID_PARAMS, json!(1)));
        }
    }

    #[test]
    fn a_long_caption_is_cut_and_an_empty_one_is_none() {
        let mut server = begun();
        let mut caption = |caption: Value| {
            let params = json!({"name": "send_files", "arguments": {"files": ["a"], "caption": caption, "more": 1}});
            assert_eq!(ask(&mut server, request(1, "tools/call", params)), None);
            let call = server.next_call().unwrap();
            server.answer(&call, Outcome::Failed(String::new()));
            call.send(1).unwrap().caption().map(str::to_owned)
        };
        assert_eq!(caption(json!("Before\nand after")).as_deref(), Some("Before\nand after"));
        assert_eq!(caption(json!(null)), None);
        let cut = caption(json!(format!("x{}", "é".repeat(4000)))).unwrap();
        assert_eq!(cut.len(), MAX_SEND_CAPTION - 1, "at a character");
    }

    #[test]
    fn what_isnt_a_request_gets_an_error_or_nothing_and_ends_nothing() {
        let mut server = begun();
        let mut heard = |line: &str| server.heard(&text(line)).map(|answer| read(&answer));
        for broken in ["{", "nonsense", "\u{0}", "{\"jsonrpc\":\"2.0\",\"id\":1", &"[".repeat(100_000)] {
            assert_eq!(code(heard(broken)), (PARSE_ERROR, Value::Null));
        }
        let deep = format!(r#"{{"jsonrpc":"2.0","id":1,"method":"ping","params":{}{}}}"#, r#"{"a":"#.repeat(5000), "}".repeat(5000));
        assert_eq!(code(heard(&deep)), (PARSE_ERROR, Value::Null));
        // A batch, whatever is in it, is one refusal.
        let ping = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
        for other in ["[]", &format!("[{ping},{ping}]"), "7", "null", "\"ping\""] {
            assert_eq!(code(heard(other)), (INVALID_REQUEST, Value::Null), "{other}");
        }
        for (request, id) in [
            (r#"{"jsonrpc":"2.0","id":1}"#, json!(1)),
            (r#"{"jsonrpc":"2.0","id":1,"method":7}"#, json!(1)),
            (r#"{"id":1,"method":"ping"}"#, json!(1)),
            (r#"{"jsonrpc":"1.0","id":"a","method":"ping"}"#, json!("a")),
            (r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#, Value::Null),
            (r#"{"jsonrpc":"2.0","id":1.5,"method":"ping"}"#, Value::Null),
            (r#"{"jsonrpc":"2.0","id":{"a":1},"method":"ping"}"#, Value::Null),
            ("{}", Value::Null),
        ] {
            assert_eq!(code(heard(request)), (INVALID_REQUEST, id), "{request}");
        }
        let long = format!(r#"{{"jsonrpc":"2.0","id":"{}","method":"ping"}}"#, "i".repeat(MAX_ID + 1));
        assert_eq!(code(heard(&long)), (INVALID_REQUEST, Value::Null), "an id isn't sent back whatever its length");
        assert_eq!(code(heard(r#"{"jsonrpc":"2.0","id":1,"method":"ping","params":[1]}"#)), (INVALID_PARAMS, json!(1)));
        for silent in [
            "",
            "  \t\r",
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            r#"{"jsonrpc":"2.0","method":"tools/call","params":{"name":"send_files","arguments":{"files":["a"]}}}"#,
            r#"{"jsonrpc":"2.0","method":"nobody/knows"}"#,
            r#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":1,"message":"x"}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":[1]}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/cancelled"}"#,
        ] {
            assert_eq!(heard(silent), None, "{silent}");
        }
        assert_eq!(code(server.heard(&Line::TooLong).map(|answer| read(&answer))), (INVALID_REQUEST, Value::Null));
        // It still serves.
        assert_eq!(server.next_call(), None, "a notification calls nothing");
        assert_eq!(ask(&mut server, request(u64::MAX, "ping", json!({}))).unwrap(), json!({"jsonrpc": "2.0", "id": u64::MAX, "result": {}}));
        for unknown in ["resources/list", "prompts/get", "tools/", "", "logging/setLevel"] {
            assert_eq!(code(ask(&mut server, request(1, unknown, json!({})))), (METHOD_NOT_FOUND, json!(1)));
        }
    }

    #[test]
    fn a_tool_is_neither_listed_nor_called_before_the_beginning() {
        let mut server = Server::default();
        for (method, params) in [("tools/list", json!({})), ("tools/call", sending(json!(["a"])))] {
            assert_eq!(code(ask(&mut server, request(1, method, params))), (INVALID_REQUEST, json!(1)));
        }
        assert_eq!(server.next_call(), None);
        assert!(ask(&mut server, request(1, "ping", json!({}))).unwrap()["result"].is_object());
        ask(&mut server, request(2, "initialize", json!({"protocolVersion": "2025-11-25"}))).unwrap();
        assert!(ask(&mut server, request(3, "tools/list", json!({}))).unwrap()["result"].is_object());
    }

    /// The spec's "Two at once", and past them.
    #[test]
    fn calls_wait_their_turn_and_no_more_of_them_than_the_bound() {
        let mut server = begun();
        let mut take = |id: u64| ask(&mut server, request(id, "tools/call", sending(json!([format!("{id}")]))));
        for id in 0..MAX_WAITING as u64 {
            assert_eq!(take(id), None);
        }
        assert_eq!(failed(take(99)), "32 calls are waiting already; call again once they are answered");
        // Everything else is answered meanwhile.
        assert!(ask(&mut server, request(100, "ping", json!({}))).unwrap()["result"].is_object());
        for id in 0..MAX_WAITING as u64 {
            let call = server.next_call().unwrap();
            let answer = read(&server.answer(&call, Outcome::Told(vec![FileAnswer::Shown])).unwrap());
            assert_eq!((&answer["id"], &answer["result"]["content"][0]["text"]), (&json!(id), &json!(format!("Shown: {id}"))));
        }
        assert_eq!(server.next_call(), None);
    }

    #[test]
    fn an_id_in_use_is_refused_without_answering_the_call_it_is_of() {
        let mut server = begun();
        let call = || request(5, "tools/call", sending(json!(["a"])));
        assert_eq!(ask(&mut server, call()), None);
        assert_eq!(code(ask(&mut server, call())), (INVALID_REQUEST, Value::Null), "while it waits");
        let running = server.next_call().unwrap();
        assert_eq!(code(ask(&mut server, call())), (INVALID_REQUEST, Value::Null), "while it is made");
        assert_eq!(code(ask(&mut server, request(5, "ping", json!({})))), (INVALID_REQUEST, Value::Null));
        // `5` isn't `"5"`.
        assert!(ask(&mut server, json!({"jsonrpc": "2.0", "id": "5", "method": "ping"})).unwrap()["result"].is_object());
        assert!(server.answer(&running, Outcome::Failed("no".into())).is_some());
        assert_eq!(server.next_call(), None);
        assert_eq!(ask(&mut server, call()), None, "it is free again");
    }

    #[test]
    fn a_cancelled_call_isnt_made_or_isnt_answered() {
        let mut server = begun();
        for id in 1..=3 {
            assert_eq!(ask(&mut server, request(id, "tools/call", sending(json!(["a"])))), None);
        }
        let cancel = |server: &mut Server, id: Value| {
            let notice = json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": id}});
            assert_eq!(ask(server, notice), None);
        };
        let first = server.next_call().unwrap();
        cancel(&mut server, json!(2));
        cancel(&mut server, json!("1"));
        cancel(&mut server, json!(77));
        assert!(!server.is_cancelled());
        cancel(&mut server, json!(1));
        assert!(server.is_cancelled());
        assert_eq!(server.answer(&first, Outcome::Told(vec![FileAnswer::Shown])), None);
        let third = server.next_call().unwrap();
        assert_eq!(third.id, Id::Number(3.into()), "the second is never made");
        assert!(!server.is_cancelled());
        assert!(server.answer(&third, Outcome::Told(vec![FileAnswer::Shown])).is_some());
        cancel(&mut server, json!(3));
        assert_eq!(server, begun());
    }

    /// Arbitrary bytes, and valid messages with a part of them changed:
    /// whatever comes back is a line of JSON, and the server goes on.
    #[test]
    fn no_line_of_any_bytes_breaks_it() {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut random = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let valid = [
            request(1, "initialize", json!({"protocolVersion": "2025-06-18"})).to_string(),
            modern(2, "tools/call", sending(json!(["/p/a.png", "b"]))).to_string(),
            request(3, "tools/call", json!({"name": "send_files", "arguments": {"files": ["a"], "caption": "c"}})).to_string(),
            json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 3}}).to_string(),
        ];
        let mut server = Server::default();
        for round in 0..20_000 {
            let line: Vec<u8> = if round % 4 == 0 {
                (0..random() % 64).map(|_| random() as u8).collect()
            } else {
                let mut line = valid[(random() % 4) as usize].clone().into_bytes();
                for _ in 0..1 + random() % 3 {
                    let at = (random() as usize) % line.len();
                    match random() % 3 {
                        0 => line[at] = random() as u8,
                        1 => line.truncate(at.max(1)),
                        _ => line.insert(at, b"{}[]\",:0\\"[(random() % 9) as usize]),
                    }
                }
                line
            };
            if let Some(answer) = server.heard(&Line::Text(line)) {
                assert_eq!(read(&answer)["jsonrpc"], "2.0");
            }
            assert!(server.waiting.len() <= MAX_WAITING);
            if random() % 2 == 0
                && let Some(call) = server.next_call()
            {
                let answers = vec![FileAnswer::NotFound; call.files.len()];
                if let Some(answer) = server.answer(&call, Outcome::Told(answers)) {
                    read(&answer);
                }
            }
        }
    }
}
