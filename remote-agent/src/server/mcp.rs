//! `brindle-remote mcp`: Brindle's own MCP server, which an agent starts as
//! its child, one for each start of an agent session (OpenSpec change
//! `agents-mcp-server`, design decisions 3, 5 and 6). It hands the files
//! that the agent sends to the terminal server's core, and says what became
//! of them.
//!
//! - **What it is told** is in its environment: where the core listens
//!   ([`ENDPOINT_VARIABLE`]) and which start it is of ([`TOKEN_VARIABLE`]).
//!   It takes no arguments, and gives the token and the paths to nobody but
//!   the core.
//! - **One thread reads lines and the main one does the rest** ([`Role`]):
//!   it judges each line with the pure [`protocol`], makes the calls in
//!   turn, and alone writes to stdout, which holds MCP messages and nothing
//!   else. While it waits for the core it goes on taking lines, so a ping is
//!   answered, a cancel is heard, and the end of stdin ends it during a call
//!   too.
//! - **It connects for each call**, so a core that restarts between two
//!   needs nothing, and once when it starts, to say that it is there. It
//!   never starts a core: with none there it tries for [`AWAY_LIMIT`], and
//!   then the call has failed. A connection that ends after the files were
//!   handed over is made again, once, with the same number, by which the
//!   core knows the call.
//! - **It ends** when its stdin does, which is also what an agent's death
//!   does to it, and when its stdout is gone. Should the main thread be held
//!   by a core or an agent that takes nothing, the reading thread ends the
//!   process ([`END_LIMIT`], [`UNTAKEN_LIMIT`]).
//!
//! It is a role beside the core and the holder and names neither
//! (`ports R15`). `process R8` says why it has no readiness loop.

pub mod protocol;

use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError};
use std::thread;
use std::time::{Duration, Instant};

use brindle_remote_protocol::Frame;
use brindle_remote_protocol::tools::{
    BUSY, CoreToTool, FileAnswer, OVER, PROTOCOLS, ToolHello, ToolSend, ToolToCore, ToolToken,
};

use self::protocol::{Call, Line, MAX_LINE, NOT_NOW, Outcome, Server, UNSURE};
use super::build_id;
use super::conn::{self, Conn};
use super::platform::{listen, sys};
use crate::acp::reduce::{ENDPOINT_VARIABLE, TOKEN_VARIABLE};

/// How long a core that isn't there is tried for: an upgrade's next one is
/// listening well within it.
const AWAY_LIMIT: Duration = Duration::from_secs(15);

/// How long a core may take to answer a `TOOL_HELLO`.
const GREET_LIMIT: Duration = Duration::from_secs(5);

/// How long a core may take to answer a `TOOL_SEND`: it looks at a call's
/// files and copies them within 30 s, and stores what it found.
const ANSWER_LIMIT: Duration = Duration::from_secs(40);

/// How long a call takes at most, its second try included. Only a core that
/// goes in the middle of a call makes one take over 40 s.
const CALL_LIMIT: Duration = Duration::from_secs(75);

/// How long after a try that found no core the next one comes.
const TRY_AGAIN: Duration = Duration::from_millis(100);

/// How long the process may live on once its stdin has ended.
const END_LIMIT: Duration = Duration::from_secs(5);

/// How long the main thread may leave a line untaken. It takes them during
/// a call too, so only an agent that reads no answers, or a core that hangs
/// before it accepts, keeps it from them.
const UNTAKEN_LIMIT: Duration = Duration::from_secs(60);

/// How many lines wait between the two threads.
const LINES: usize = 4;

/// Runs `brindle-remote mcp`, until its stdin ends.
pub fn run(args: &[String]) -> Result<(), String> {
    if !args.is_empty() {
        return Err("mcp takes no arguments: an agent that Brindle runs starts it".into());
    }
    let core = Core::from_env(|name| std::env::var_os(name).and_then(|value| value.into_string().ok()))?;
    let (sender, lines) = mpsc::sync_channel(LINES);
    thread::Builder::new()
        .name("mcp-stdin".into())
        .spawn(move || read_to_the_end(sender))
        .map_err(|error| format!("can't read what the agent sends: {error}"))?;
    let mut role = Role { server: Server::default(), lines, out: io::stdout(), core };
    match role.serve() {
        End::Closed => {}
        End::Unheard(error) => log(&format!("the agent takes no more answers: {error}")),
    }
    Ok(())
}

/// Hands stdin's lines over until it ends, which the main thread sees as
/// `sender` goes. The process then has [`END_LIMIT`] to end by itself.
fn read_to_the_end(sender: SyncSender<Line>) {
    let mut input = io::stdin().lock();
    while let Ok(Some(line)) = next_line(&mut input) {
        if !hand_over(&sender, line, UNTAKEN_LIMIT) {
            log("what the agent sends isn't taken; ending");
            process::exit(1);
        }
    }
    drop(sender);
    thread::sleep(END_LIMIT);
    process::exit(0);
}

/// Gives `line` to the main thread, waiting at most `limit` for it to take
/// one: a channel's own send would wait for good, and never read that stdin
/// ended.
fn hand_over(sender: &SyncSender<Line>, line: Line, limit: Duration) -> bool {
    let until = Instant::now() + limit;
    let mut line = line;
    loop {
        line = match sender.try_send(line) {
            Ok(()) => return true,
            Err(TrySendError::Disconnected(_)) => return false,
            Err(TrySendError::Full(line)) => line,
        };
        if Instant::now() >= until {
            return false;
        }
        thread::sleep(Duration::from_millis(5));
    }
}

/// The next line of `input` without its line end, or `None` at its end. Of
/// one longer than [`MAX_LINE`] nothing is kept.
fn next_line(input: &mut impl BufRead) -> io::Result<Option<Line>> {
    let mut line = Vec::new();
    let mut too_long = false;
    let mut any = false;
    loop {
        let read = match input.fill_buf() {
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if read.is_empty() {
            break;
        }
        any = true;
        let end = read.iter().position(|byte| *byte == b'\n');
        let part = &read[..end.unwrap_or(read.len())];
        too_long |= line.len() + part.len() > MAX_LINE;
        if too_long {
            line = Vec::new();
        } else {
            line.extend_from_slice(part);
        }
        let used = end.map_or(read.len(), |end| end + 1);
        input.consume(used);
        if end.is_some() {
            break;
        }
    }
    Ok(any.then_some(if too_long { Line::TooLong } else { Line::Text(line) }))
}

/// A line on stderr, which an agent may show or keep: never a path, a
/// caption or the token. A stderr that is gone is no reason to end.
fn log(text: &str) {
    let _ = writeln!(io::stderr(), "brindle-remote mcp: {text}");
}

/// The core this server was told of, and which start of it it is.
struct Core {
    endpoint: PathBuf,
    token: ToolToken,
    build: String,
}

impl Core {
    /// What `variable` says of it. The errors name a variable, never what is
    /// in it.
    fn from_env(variable: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let missing = |name: &str| format!("mcp is started by an agent that Brindle runs: {name} isn't set, or can't be read");
        let endpoint = variable(ENDPOINT_VARIABLE).filter(|endpoint| !endpoint.is_empty());
        let token = variable(TOKEN_VARIABLE).as_deref().and_then(ToolToken::parse);
        Ok(Self {
            endpoint: endpoint.ok_or_else(|| missing(ENDPOINT_VARIABLE))?.into(),
            token: token.ok_or_else(|| missing(TOKEN_VARIABLE))?,
            // Only for the core's log.
            build: build_id::current().unwrap_or_default(),
        })
    }

    fn hello(&self) -> ToolToCore {
        ToolToCore::Hello(ToolHello {
            min: PROTOCOLS.min,
            max: PROTOCOLS.max,
            token: self.token.clone(),
            build: self.build.clone(),
        })
    }
}

/// Why the role is over.
#[derive(Debug)]
enum End {
    /// Its stdin ended.
    Closed,
    /// Its stdout takes nothing more.
    Unheard(io::Error),
}

/// What asking the core came to.
#[derive(Debug, PartialEq, Eq)]
enum Asked {
    /// It knows this server, which asked nothing more.
    Known,
    Sent(Vec<FileAnswer>),
    /// It refused, with these words for the agent.
    Refused(String),
    /// No core answered in time, and none was given the files.
    Away,
    /// The core went after it was given the files, or didn't answer.
    Lost { gone: bool },
    /// The agent cancelled the call meanwhile, or made the first one while
    /// the core was only told that the server is there.
    Cancelled,
}

/// What came of waiting for a message.
enum Waited {
    Message(Frame),
    Gone,
    TimedOut,
    Cancelled,
}

struct Role<O> {
    server: Server,
    lines: Receiver<Line>,
    out: O,
    core: Core,
}

impl<O: Write> Role<O> {
    fn serve(&mut self) -> End {
        let served = (|| -> Result<(), End> {
            self.say_it_is_there()?;
            loop {
                while let Some(call) = self.server.next_call() {
                    let outcome = self.make(&call)?;
                    let answer = self.server.answer(&call, outcome);
                    self.say(answer)?;
                }
                let line = self.lines.recv().map_err(|_| End::Closed)?;
                self.hear(&line)?;
            }
        })();
        match served {
            Ok(()) => End::Closed,
            Err(end) => end,
        }
    }

    /// Tells the core that this start's server is there (decision 8's third
    /// condition). A core that can't be told now hears it with the first
    /// call.
    fn say_it_is_there(&mut self) -> Result<(), End> {
        let until = Instant::now() + AWAY_LIMIT;
        match self.ask(None, until, until)? {
            Asked::Known => {}
            Asked::Refused(why) => log(&format!("the terminal server refused this server: {why}")),
            Asked::Away => log("the terminal server can't be reached"),
            Asked::Sent(_) | Asked::Lost { .. } | Asked::Cancelled => {}
        }
        Ok(())
    }

    /// Makes `call`: its files are given to the core, and once more when the
    /// core went before it answered.
    fn make(&mut self, call: &Call) -> Result<Outcome, End> {
        let failed = |why: &str| Ok(Outcome::Failed(why.to_owned()));
        // Random, so that no other server of this start gives the same.
        let Some(number) = sys::random_u64() else {
            return failed(NOT_NOW);
        };
        let send = match call.send(number) {
            Ok(send) => send,
            Err(bad) => return Ok(Outcome::Failed(bad.to_string())),
        };
        let began = Instant::now();
        let over = began + CALL_LIMIT;
        let mut again = false;
        loop {
            let away = (Instant::now() + AWAY_LIMIT).min(over);
            match self.ask(Some(&send), away, over)? {
                Asked::Sent(answers) => return Ok(Outcome::Told(answers)),
                Asked::Refused(why) => return Ok(Outcome::Failed(why)),
                Asked::Lost { gone: true } if !again => again = true,
                Asked::Lost { gone } => {
                    log(&format!("gave up after {:?}: Lost, gone: {gone}, second try: {again}", began.elapsed()));
                    return failed(UNSURE);
                }
                Asked::Away if again => {
                    log(&format!("gave up after {:?}: Away, second try: true", began.elapsed()));
                    return failed(UNSURE);
                }
                Asked::Away => {
                    log(&format!("gave up after {:?}: Away, second try: false", began.elapsed()));
                    return failed(NOT_NOW);
                }
                // Nobody reads a cancelled call's outcome.
                Asked::Known | Asked::Cancelled => return failed(NOT_NOW),
            }
        }
    }

    /// Asks the core on a connection of its own: that it knows this server,
    /// and `send`. A core that isn't there, or goes before it answers the
    /// hello, is tried until `away`; the rest ends at `over`.
    fn ask(&mut self, send: Option<&ToolSend>, away: Instant, over: Instant) -> Result<Asked, End> {
        let mut conn = loop {
            let greeted = match connect(&self.core) {
                Ok(mut conn) => {
                    let until = (Instant::now() + GREET_LIMIT).min(over);
                    match self.wait_for(&mut conn, until)? {
                        Waited::Message(frame) => match CoreToTool::decode(&frame) {
                            Ok(CoreToTool::Welcome(_)) => Some(conn),
                            Ok(CoreToTool::Error(error)) => return Ok(Asked::Refused(for_the_agent(error.message))),
                            Ok(CoreToTool::Sent(_)) | Err(_) => return Ok(Asked::Refused(NOT_NOW.into())),
                        },
                        Waited::Gone | Waited::TimedOut => None,
                        Waited::Cancelled => return Ok(Asked::Cancelled),
                    }
                }
                Err(_) => None,
            };
            if let Some(conn) = greeted {
                break conn;
            }
            // A call says that the server is there as well as this does, and
            // has the whole of its own time for it.
            if self.server.is_cancelled() || (send.is_none() && self.server.has_calls()) {
                return Ok(Asked::Cancelled);
            }
            if Instant::now() >= away {
                return Ok(Asked::Away);
            }
            self.take_lines(TRY_AGAIN)?;
        };
        let Some(send) = send else {
            return Ok(Asked::Known);
        };
        if queue(&mut conn, &ToolToCore::Send(send.clone())).is_err() {
            return Ok(Asked::Refused(NOT_NOW.into()));
        }
        let until = (Instant::now() + ANSWER_LIMIT).min(over);
        Ok(match self.wait_for(&mut conn, until)? {
            Waited::Message(frame) => match CoreToTool::decode(&frame) {
                Ok(CoreToTool::Sent(sent)) => Asked::Sent(sent.files().to_vec()),
                Ok(CoreToTool::Error(error)) => Asked::Refused(error.message),
                Ok(CoreToTool::Welcome(_)) | Err(_) => Asked::Lost { gone: false },
            },
            Waited::Gone => Asked::Lost { gone: true },
            Waited::TimedOut => Asked::Lost { gone: false },
            Waited::Cancelled => Asked::Cancelled,
        })
    }

    /// Waits until `until` for the core's next message, taking the agent's
    /// lines meanwhile.
    fn wait_for(&mut self, conn: &mut Conn, until: Instant) -> Result<Waited, End> {
        loop {
            // What came before the end still counts (`process R10`).
            let ended = conn.flush().is_err() | conn.read_available().unwrap_or(true);
            match conn.next_frame() {
                Ok(Some(frame)) => return Ok(Waited::Message(frame)),
                Ok(None) if !ended => {}
                Ok(None) | Err(_) => return Ok(Waited::Gone),
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(Waited::TimedOut);
            }
            // At most 100 ms, after which the lines are looked at again.
            conn::wait(&[&*conn], left);
            self.take_lines(Duration::ZERO)?;
            if self.server.is_cancelled() {
                return Ok(Waited::Cancelled);
            }
        }
    }

    /// Takes the lines that come within `wait`, or only those there already.
    fn take_lines(&mut self, wait: Duration) -> Result<(), End> {
        let until = Instant::now() + wait;
        // No more than the reading thread can have ready at once, so an
        // agent that never stops writing doesn't hold a call up.
        for _ in 0..=LINES {
            let left = until.saturating_duration_since(Instant::now());
            let line = if left.is_zero() {
                match self.lines.try_recv() {
                    Ok(line) => line,
                    Err(TryRecvError::Empty) => return Ok(()),
                    Err(TryRecvError::Disconnected) => return Err(End::Closed),
                }
            } else {
                match self.lines.recv_timeout(left) {
                    Ok(line) => line,
                    Err(RecvTimeoutError::Timeout) => return Ok(()),
                    Err(RecvTimeoutError::Disconnected) => return Err(End::Closed),
                }
            };
            self.hear(&line)?;
        }
        Ok(())
    }

    fn hear(&mut self, line: &Line) -> Result<(), End> {
        let answer = self.server.heard(line);
        self.say(answer)
    }

    /// Writes one message, whole.
    fn say(&mut self, answer: Option<String>) -> Result<(), End> {
        let Some(mut answer) = answer else {
            return Ok(());
        };
        answer.push('\n');
        self.out.write_all(answer.as_bytes()).and_then(|()| self.out.flush()).map_err(End::Unheard)
    }
}

/// A connection to `core` with the hello on its way.
fn connect(core: &Core) -> io::Result<Conn> {
    let mut conn = Conn::new(listen::connect(&core.endpoint)?)?;
    queue(&mut conn, &core.hello())?;
    Ok(conn)
}

fn queue(conn: &mut Conn, message: &ToolToCore) -> io::Result<()> {
    conn.queue(&message.encode()?);
    Ok(())
}

/// A refused hello's words, when they are for the agent. A core from before
/// this protocol, or with no version in common, says something of messages
/// and versions.
fn for_the_agent(refusal: String) -> String {
    match refusal.as_str() {
        OVER | BUSY => refusal,
        _ => NOT_NOW.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufReader, Read};

    use super::*;

    /// Each line of `bytes`, read through a buffer of `size`.
    fn lines(bytes: &[u8], size: usize) -> Vec<Line> {
        let mut input = BufReader::with_capacity(size, bytes);
        std::iter::from_fn(|| next_line(&mut input).unwrap()).collect()
    }

    #[test]
    fn lines_are_read_whole_whatever_the_buffer_and_the_last_without_its_end() {
        let text = |line: &str| Line::Text(line.as_bytes().to_vec());
        for size in [1, 2, 3, 64] {
            assert_eq!(lines(b"one\n\ntwo\r\nlast", size), [text("one"), text(""), text("two\r"), text("last")]);
            assert_eq!(lines(b"", size), []);
            assert_eq!(lines(b"\n", size), [text("")]);
        }
    }

    #[test]
    fn a_line_past_the_bound_is_dropped_and_the_next_one_read() {
        let mut bytes = vec![b'a'; MAX_LINE];
        bytes.push(b'\n');
        bytes.extend(vec![b'b'; MAX_LINE + 1]);
        bytes.extend(b"\nnext\n");
        bytes.extend(vec![b'c'; 3 * MAX_LINE]);
        assert_eq!(
            lines(&bytes, 8192),
            [Line::Text(vec![b'a'; MAX_LINE]), Line::TooLong, Line::Text(b"next".to_vec()), Line::TooLong]
        );
    }

    /// An endless line keeps nothing in memory while it is skipped.
    #[test]
    fn an_endless_line_is_skipped_to_the_end() {
        let mut input = BufReader::new(io::repeat(b'x').take(64 * MAX_LINE as u64));
        assert_eq!(next_line(&mut input).unwrap(), Some(Line::TooLong));
        assert_eq!(next_line(&mut input).unwrap(), None);
    }

    #[test]
    fn a_line_nobody_takes_is_given_up() {
        let (sender, lines) = mpsc::sync_channel(1);
        assert!(hand_over(&sender, Line::TooLong, Duration::ZERO));
        assert!(!hand_over(&sender, Line::TooLong, Duration::ZERO), "the one before it still waits");
        assert_eq!(lines.recv(), Ok(Line::TooLong));
        assert!(hand_over(&sender, Line::TooLong, Duration::ZERO));
        drop(lines);
        assert!(!hand_over(&sender, Line::TooLong, UNTAKEN_LIMIT), "the main thread is gone");
    }

    /// Both variables are needed, and the error quotes neither.
    #[test]
    fn a_server_no_agent_was_told_to_start_says_which_variable_it_lacks() {
        let token = "00112233445566778899aabbccddeeff";
        let from = |endpoint: Option<&str>, token: Option<&str>| {
            Core::from_env(|name| {
                let value = if name == ENDPOINT_VARIABLE { endpoint } else { token };
                value.map(str::to_owned)
            })
            .map(|core| core.endpoint)
        };
        assert_eq!(from(Some("/run/core.sock"), Some(token)), Ok(PathBuf::from("/run/core.sock")));
        for (endpoint, given, named) in [
            (None, Some(token), ENDPOINT_VARIABLE),
            (Some(""), Some(token), ENDPOINT_VARIABLE),
            (Some("/run/core.sock"), None, TOKEN_VARIABLE),
            (Some("/run/core.sock"), Some("00112233445566778899aabbccddeef"), TOKEN_VARIABLE),
        ] {
            let error = from(endpoint, given).unwrap_err();
            assert!(error.contains(named) && !error.contains("0011") && !error.contains("/run"), "{error}");
        }
    }

    /// An older core refuses the first message as one it doesn't know, and
    /// one of other versions names them: neither is for the agent.
    #[test]
    fn only_words_written_for_the_agent_reach_it() {
        assert_eq!(for_the_agent(OVER.into()), OVER);
        assert_eq!(for_the_agent(BUSY.into()), BUSY);
        for words in ["the first message must be HELLO", "no common protocol version: offered 2–3, supported 1", ""] {
            assert_eq!(for_the_agent(words.into()), NOT_NOW);
        }
    }
}
