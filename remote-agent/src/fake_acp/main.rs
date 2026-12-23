//! `brindle-fake-acp-agent SCRIPT [ARG…]`: an ACP agent played from a
//! script, for the terminal server's tests (OpenSpec change
//! `agents-sessions`, design decision 16). It is built with the helper and
//! never packaged.
//!
//! The script's steps are [`script`]'s, read and checked whole before the
//! first one runs; the `ARG`s after the script choose its `args` section
//! (none: the steps before the first section), and an `ARG` list no
//! section is for is a usage error. This is the thin loop that plays them:
//! it reads JSON-RPC lines from stdin, writes lines to stdout and stderr,
//! appends the messages an `expect` or `expect-response` matched to the
//! `record` file, writes its environment for `record-env`, and waits for
//! `wait-file` gates. A `respond` answers the last request an `expect`
//! matched: a notification matched since doesn't change which; a
//! `respond-to` answers the request its id names, and a `respond-in` the
//! last request an `expect-in` of its session matched. The lines an
//! `expect-in` skips are kept, and every later expect looks through them
//! before it reads on.
//!
//! - **When the script runs out** without an `exit`, the agent idles as a
//!   real one would: it reads (and drops) stdin until it closes, then exits
//!   0.
//! - **A `wait-file`** looks for its file every 10 ms, with no limit: the
//!   test that wrote the gate creates the file, and a hang-up ends an agent
//!   still waiting.
//! - **A `pace`** spaces the writes after it against a deadline on the
//!   monotonic clock, so the spacing doesn't drift with the time each write
//!   takes; the first write after it goes at once.
//! - **Exit statuses:** a script's own `exit`, 0 after idling, 2 for a usage
//!   error or a script that doesn't parse, and 3 when a step can't be played
//!   (stdin closed before an `expect`'s method or an `expect-response`'s
//!   response came, a response when every `expect` so far matched a
//!   notification, or an IO error), said on stderr.

// railway R3, types R2: no `_ =>` on one of Brindle's own enums. Non-test
// code only, as in the helper's root.
#![cfg_attr(not(test), warn(clippy::wildcard_enum_match_arm))]

mod script;

use std::collections::{HashMap, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitCode, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use brindle_remote_protocol::serde_json::Value;

use script::{McpServer, Received, Step};

/// How often a `wait-file` looks for its file.
const GATE_POLL: Duration = Duration::from_millis(10);

/// Why a step couldn't be played.
enum Fault {
    /// Stdin closed before a message with this method (or the response
    /// named so) came.
    Closed { method: String },
    /// A `respond` or `respond-error` when every `expect` so far matched a
    /// notification, which has no `id` to answer.
    NoId { method: String },
    /// An `mcp-call` before any conversation gave the agent an MCP server.
    NoServer { tool: String },
    /// The MCP server's output ended before the answer to a call came.
    McpClosed { tool: String },
    /// A read or write failed; `what` names it.
    Io { what: String, error: io::Error },
}

impl Fault {
    fn io(what: impl Into<String>) -> impl FnOnce(io::Error) -> Self {
        let what = what.into();
        move |error| Self::Io { what, error }
    }
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Closed { method } => write!(f, "stdin closed before {method} came"),
            Self::NoId { method } => {
                write!(f, "the {method} it answers is a notification, with no id")
            }
            Self::NoServer { tool } => write!(
                f,
                "mcp-call {tool} comes before a session/new, session/load or session/resume that gave an MCP server"
            ),
            Self::McpClosed { tool } => {
                write!(f, "the MCP server ended before it answered {tool}")
            }
            Self::Io { what, error } => write!(f, "{what}: {error}"),
        }
    }
}

/// An MCP server the agent started from what a conversation gave it, and
/// the agent's end of its pipes. Ended with the agent.
struct McpClient {
    server: McpServer,
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    /// The id of the next call; 0 was the handshake's.
    next: u64,
}

impl McpClient {
    /// Starts `server` as an agent does, and initializes it.
    fn start(server: &McpServer) -> Result<Self, Fault> {
        let mut command = Command::new(&server.command);
        command
            .args(&server.args)
            .envs(server.env.iter().cloned())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let what = format!("starting the MCP server {}", server.command);
        let mut child = command.spawn().map_err(Fault::io(what.clone()))?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(Fault::Io {
                what,
                error: io::Error::other("no pipes"),
            });
        };
        let mut client = Self {
            server: server.clone(),
            child,
            input,
            output: BufReader::new(output),
            next: 1,
        };
        client.say(&script::mcp_initialize_line())?;
        client.answer_to(0, "initialize")?;
        client.say(&script::mcp_initialized_line())?;
        Ok(client)
    }

    fn say(&mut self, line: &str) -> Result<(), Fault> {
        write_text(&mut self.input, line)
    }

    /// Reads until the answer to request `id`, which it gives whole.
    fn answer_to(&mut self, id: u64, tool: &str) -> Result<String, Fault> {
        let mut line = String::new();
        loop {
            line.clear();
            let read = self
                .output
                .read_line(&mut line)
                .map_err(Fault::io("reading the MCP server"))?;
            if read == 0 {
                return Err(Fault::McpClosed {
                    tool: tool.to_owned(),
                });
            }
            if script::mcp_answers(&line, id) {
                return Ok(line.trim_end().to_owned());
            }
        }
    }

    /// Calls `tool` and waits for its answer.
    fn call(&mut self, tool: &str, arguments: &Value) -> Result<String, Fault> {
        let id = self.next;
        self.next += 1;
        self.say(&script::mcp_call_line(id, tool, arguments))?;
        self.answer_to(id, tool)
    }
}

/// The client of the server a conversation gave, started now if it isn't:
/// a new conversation's server is another process. `step` names the step
/// that needs it, for the fault.
fn running<'a>(
    mcp: &'a mut Option<McpClient>,
    server: Option<&McpServer>,
    step: &str,
) -> Result<&'a mut McpClient, Fault> {
    let Some(named) = server else {
        return Err(Fault::NoServer {
            tool: step.to_owned(),
        });
    };
    let client = match mcp.take() {
        Some(client) if client.server == *named => client,
        Some(_) | None => McpClient::start(named)?,
    };
    Ok(mcp.insert(client))
}

impl Drop for McpClient {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
    }
}

/// The spacing of the writes after a `pace`.
enum Pacing {
    Off,
    /// Each write waits for `next` (none: the first goes at once), and the
    /// one after it for `every` later.
    Every { every: Duration, next: Option<Instant> },
}

impl Pacing {
    fn every(every: Duration) -> Self {
        if every.is_zero() {
            Self::Off
        } else {
            Self::Every { every, next: None }
        }
    }

    /// Waits for this write's turn.
    fn wait(&mut self) {
        let Self::Every { every, next } = self else { return };
        let now = Instant::now();
        let at = next.unwrap_or(now);
        if at > now {
            thread::sleep(at - now);
        }
        *next = Some(at + *every);
    }
}

/// How the script ended.
enum End {
    /// An `exit` step.
    Exit(i32),
    /// The steps ran out, and stdin then closed.
    Idled,
}

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let Some(path) = args.next() else {
        eprintln!("usage: brindle-fake-acp-agent SCRIPT [ARG…]");
        return ExitCode::from(2);
    };
    let words: Vec<String> = args.map(|arg| arg.to_string_lossy().into_owned()).collect();
    let path = Path::new(&path);
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => {
            eprintln!(
                "brindle-fake-acp-agent: can't read {}: {error}",
                path.display()
            );
            return ExitCode::from(2);
        }
    };
    let script = match script::parse(&text) {
        Ok(script) => script,
        Err(bad) => {
            eprintln!("brindle-fake-acp-agent: {}: {bad}", path.display());
            return ExitCode::from(2);
        }
    };
    let Some(steps) = script.steps_for(&words) else {
        eprintln!(
            "brindle-fake-acp-agent: {} has no args section for {:?}",
            path.display(),
            words.join(" ")
        );
        return ExitCode::from(2);
    };
    match play(steps) {
        Ok(End::Exit(code)) => std::process::exit(code),
        Ok(End::Idled) => ExitCode::SUCCESS,
        Err(fault) => {
            eprintln!("brindle-fake-acp-agent: {fault}");
            ExitCode::from(3)
        }
    }
}

/// The last request an `expect` matched: its method and its `id`, if any.
struct Last {
    method: String,
    id: Option<Value>,
}

/// Plays `steps` in order.
fn play(steps: &[Step]) -> Result<End, Fault> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut record: Option<File> = None;
    let mut all: Option<File> = None;
    let mut prompts: Option<File> = None;
    let mut last: Option<Last> = None;
    // The last request each session's `expect-in` matched.
    let mut last_in: HashMap<String, Last> = HashMap::new();
    // The lines an `expect-in` skipped, oldest first, for later expects.
    let mut kept: VecDeque<(Vec<u8>, Received)> = VecDeque::new();
    let mut line = Vec::new();
    let mut pacing = Pacing::Off;
    // The MCP server the last conversation opened gave, the one started
    // from it, and where its answers are recorded.
    let mut server: Option<McpServer> = None;
    let mut mcp: Option<McpClient> = None;
    let mut mcp_record: Option<File> = None;
    let mut at = 0;
    while let Some(step) = steps.get(at) {
        at += 1;
        match step {
            // A later run skips to the steps after `again`; the first
            // marks its run and plays on, idling at `again`.
            Step::Once { path } => {
                if Path::new(path).exists() {
                    at = steps[at..]
                        .iter()
                        .position(|step| matches!(step, Step::Again))
                        .map_or(steps.len(), |again| at + again + 1);
                } else {
                    File::create(path).map_err(Fault::io(format!("creating {path}")))?;
                }
            }
            Step::Again => break,
            Step::Record { path } => record = Some(appending(path)?),
            Step::RecordAll { path } => all = Some(appending(path)?),
            Step::RecordPrompts { path } => prompts = Some(appending(path)?),
            Step::Expect { method } => {
                let wanted = |received: &Received| received.method.as_deref() == Some(method);
                let records = Records {
                    matched: record.as_mut(),
                    all: all.as_mut(),
                    prompts: prompts.as_mut(),
                };
                let reading = Reading {
                    input: &mut input,
                    line: &mut line,
                    kept: &mut kept,
                    keep: false,
                };
                let received = expect(reading, method, wanted, records)?;
                let id = received.id;
                if received.server.is_some() {
                    server = received.server;
                }
                // A notification leaves the request a response answers.
                if id.is_some() || last.is_none() {
                    last = Some(Last {
                        method: method.clone(),
                        id,
                    });
                }
            }
            Step::ExpectIn { session, method } => {
                let wanted = |received: &Received| received.is_in(session, method);
                let records = Records {
                    matched: record.as_mut(),
                    all: all.as_mut(),
                    prompts: prompts.as_mut(),
                };
                let reading = Reading {
                    input: &mut input,
                    line: &mut line,
                    kept: &mut kept,
                    keep: true,
                };
                let what = format!("{method} in {session}");
                let received = expect(reading, &what, wanted, records)?;
                let id = received.id;
                if received.server.is_some() {
                    server = received.server;
                }
                if id.is_some() || last.is_none() {
                    last = Some(Last {
                        method: method.clone(),
                        id: id.clone(),
                    });
                }
                if id.is_some() || !last_in.contains_key(session) {
                    last_in.insert(
                        session.clone(),
                        Last {
                            method: method.clone(),
                            id,
                        },
                    );
                }
            }
            Step::RespondIn { session, result } => {
                let id = answering(last_in.get(session))?;
                write_text(&mut output, &script::result_line(id, result))?;
            }
            Step::ExpectResponse { id } => {
                let what = format!("the response to {id}");
                let wanted = |received: &Received| received.answers(id);
                let records = Records {
                    matched: record.as_mut(),
                    all: all.as_mut(),
                    prompts: None,
                };
                let reading = Reading {
                    input: &mut input,
                    line: &mut line,
                    kept: &mut kept,
                    keep: false,
                };
                expect(reading, &what, wanted, records)?;
            }
            Step::Send { line } => {
                pacing.wait();
                write_line(&mut output, &script::with_server(line, server.as_ref()))?;
            }
            Step::SendRaw { text } => {
                pacing.wait();
                write_line(&mut output, text)?;
            }
            Step::SendPart { text } => {
                pacing.wait();
                write_text(&mut output, text)?;
            }
            Step::Pace { every } => pacing = Pacing::every(*every),
            Step::Respond { result } => {
                let id = answering(last.as_ref())?;
                write_text(&mut output, &script::result_line(id, result))?;
            }
            Step::RespondError {
                code,
                message,
                data,
            } => {
                let id = answering(last.as_ref())?;
                let text = script::error_line(id, *code, message, data.as_ref());
                write_text(&mut output, &text)?;
            }
            Step::RespondTo { id, result } => {
                write_text(&mut output, &script::result_line(id, result))?;
            }
            Step::RespondErrorTo {
                id,
                code,
                message,
                data,
            } => {
                let text = script::error_line(id, *code, message, data.as_ref());
                write_text(&mut output, &text)?;
            }
            Step::RecordEnv { path } => record_env(path)?,
            Step::RecordMcp { path } => mcp_record = Some(appending(path)?),
            Step::McpStart => {
                running(&mut mcp, server.as_ref(), "mcp-start")?;
            }
            Step::McpCall { tool, arguments } => {
                let answer = running(&mut mcp, server.as_ref(), tool)?.call(tool, arguments)?;
                if let Some(file) = mcp_record.as_mut() {
                    writeln!(file, "{answer}").map_err(Fault::io("writing the MCP answers"))?;
                }
            }
            Step::Stderr { text } => {
                let mut error = io::stderr().lock();
                writeln!(error, "{text}")
                    .and_then(|()| error.flush())
                    .map_err(Fault::io("writing to stderr"))?;
            }
            Step::WaitFile { path } => {
                while !Path::new(path).exists() {
                    thread::sleep(GATE_POLL);
                }
            }
            Step::Exit { code } => return Ok(End::Exit(*code)),
        }
    }
    // Idle until stdin closes, as an agent with nothing left to say.
    loop {
        line.clear();
        let read = input
            .read_until(b'\n', &mut line)
            .map_err(Fault::io("reading stdin"))?;
        if read == 0 {
            return Ok(End::Idled);
        }
    }
}

/// Where an `expect` reads from: stdin, its line buffer, and the lines an
/// `expect-in` kept; with `keep`, the lines this one skips are kept too.
struct Reading<'a, R> {
    input: &'a mut R,
    line: &'a mut Vec<u8>,
    kept: &'a mut VecDeque<(Vec<u8>, Received)>,
    keep: bool,
}

/// The first kept line `wanted`, oldest first, else lines read until a
/// message `wanted` comes (`method` names it for the fault), appending it
/// to `record`; gives its `id`. Lines read before it are skipped, or kept
/// for later expects when the reading says so.
fn expect(
    reading: Reading<'_, impl BufRead>,
    method: &str,
    wanted: impl Fn(&Received) -> bool,
    records: Records<'_>,
) -> Result<Received, Fault> {
    let Reading {
        input,
        line,
        kept,
        keep,
    } = reading;
    let Records {
        matched,
        mut all,
        prompts,
    } = records;
    let found = match kept.iter().position(|(_, received)| wanted(received)) {
        Some(at) => kept.remove(at),
        None => None,
    };
    let (bytes, received) = match found {
        Some(found) => found,
        None => loop {
            line.clear();
            let read = input
                .read_until(b'\n', line)
                .map_err(Fault::io("reading stdin"))?;
            if read == 0 {
                return Err(Fault::Closed {
                    method: method.to_owned(),
                });
            }
            let Some(received) = Received::parse(line) else {
                continue;
            };
            // One write per message, so a reader sees whole lines.
            if line.last() != Some(&b'\n') {
                line.push(b'\n');
            }
            if let Some(file) = all.as_deref_mut() {
                file.write_all(line)
                    .map_err(Fault::io("writing the record of every message"))?;
            }
            if wanted(&received) {
                break (std::mem::take(line), received);
            }
            if keep {
                kept.push_back((line.clone(), received));
            }
        },
    };
    if let Some(file) = matched {
        file.write_all(&bytes)
            .map_err(Fault::io("writing the record"))?;
    }
    if let (Some(file), Some(summary)) = (prompts, script::prompt_summary(&bytes)) {
        file.write_all(summary.as_bytes())
            .map_err(Fault::io("writing the record of prompts"))?;
    }
    Ok(received)
}

/// The files an `expect` appends to: the message it matched (`record`'s),
/// every message it read (`record-all`'s), and the prompt it matched summed
/// up (`record-prompts`').
struct Records<'a> {
    matched: Option<&'a mut File>,
    all: Option<&'a mut File>,
    prompts: Option<&'a mut File>,
}

/// `path` opened for appending, created if it isn't there.
fn appending(path: &str) -> Result<File, Fault> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(Fault::io(format!("opening {path}")))
}

/// The `id` a response answers: the last expected message's.
fn answering(last: Option<&Last>) -> Result<&Value, Fault> {
    // The parser refuses a response before any expect, so `last` is set.
    let last = last.ok_or_else(|| Fault::NoId {
        method: "nothing".to_owned(),
    })?;
    last.id.as_ref().ok_or_else(|| Fault::NoId {
        method: last.method.clone(),
    })
}

/// Writes the agent's environment to `path` ([`script::env_text`]), whole:
/// through a file beside it renamed into place, so a reader never sees a
/// part.
fn record_env(path: &str) -> Result<(), Fault> {
    let vars = std::env::vars_os().map(|(key, value)| {
        (
            key.to_string_lossy().into_owned(),
            value.to_string_lossy().into_owned(),
        )
    });
    let partial = format!("{path}.partial");
    fs::write(&partial, script::env_text(vars))
        .and_then(|()| fs::rename(&partial, path))
        .map_err(Fault::io(format!("writing the environment to {path}")))
}

fn write_line(output: &mut impl Write, text: &str) -> Result<(), Fault> {
    let mut line = String::with_capacity(text.len() + 1);
    line.push_str(text);
    line.push('\n');
    write_text(output, &line)
}

/// Writes `text` (whole lines) and flushes, so the reader gets it at once.
fn write_text(output: &mut impl Write, text: &str) -> Result<(), Fault> {
    output
        .write_all(text.as_bytes())
        .and_then(|()| output.flush())
        .map_err(Fault::io("writing to stdout"))
}
