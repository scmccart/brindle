//! What a failed wait on a server shows, so a timeout on a loaded CI
//! machine says why from its own message (a Windows run can't be watched):
//! how long the wait took against its limit, the messages the test last
//! received, the test's own view of its sessions, the server directory's
//! other files (a fake agent's records and gates: how far its script got)
//! and the server's logs ([`super::server_logs`]).
//!
//! The clock times are the logs' own form (Unix seconds and milliseconds,
//! `daemon::timestamp`), so a message's arrival lines up with the core's
//! and holders' log lines.

use std::collections::VecDeque;
use std::fmt::{self, Debug};
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use brindle_remote_protocol::serde_json::Value;

/// How many of the last messages received a failed wait shows.
pub const FAILURE_MESSAGES: usize = 20;

/// How much of each message's `Debug` form a failed wait shows.
pub const FAILURE_MESSAGE_CHARS: usize = 400;

/// The time now in the logs' form: Unix seconds and milliseconds.
pub fn timestamp() -> String {
    stamp(SystemTime::now())
}

fn stamp(at: SystemTime) -> String {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    format!("{}.{:03}", since.as_secs(), since.subsec_millis())
}

/// `value`'s `Debug` form cut to `max` characters, ending `…` when it was
/// cut. Formatting stops there, so a large message (a 64 KiB `OUTPUT`)
/// costs no more than a small one: every message read is noted.
pub fn debug_cut(value: &impl Debug, max: usize) -> String {
    let mut bounded = Bounded {
        text: String::new(),
        left: max,
        cut: false,
    };
    // An error is the bound reached: the text so far is kept.
    let _ = fmt::write(&mut bounded, format_args!("{value:?}"));
    if bounded.cut {
        bounded.text.push('…');
    }
    bounded.text
}

/// A `fmt::Write` that takes `left` more characters, then refuses.
struct Bounded {
    text: String,
    left: usize,
    cut: bool,
}

impl fmt::Write for Bounded {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for c in s.chars() {
            if self.left == 0 {
                self.cut = true;
                return Err(fmt::Error);
            }
            self.text.push(c);
            self.left -= 1;
        }
        Ok(())
    }
}

/// When a wait began, on both clocks: the monotonic one for how long it
/// took, the wall one for lining it up with the logs.
#[derive(Debug, Clone, Copy)]
pub struct Began {
    instant: Instant,
    clock: SystemTime,
}

impl Began {
    pub fn now() -> Self {
        Self {
            instant: Instant::now(),
            clock: SystemTime::now(),
        }
    }

    /// The wall-clock time it began.
    pub fn clock(&self) -> SystemTime {
        self.clock
    }

    /// How long since it began.
    pub fn elapsed(&self) -> Duration {
        self.instant.elapsed()
    }
}

/// The last [`FAILURE_MESSAGES`] messages a test client or core received,
/// each with the time it came, and how many came in all.
#[derive(Debug, Default)]
pub struct Recent {
    lines: VecDeque<String>,
    total: usize,
}

impl Recent {
    /// Notes `message`, received now.
    pub fn push(&mut self, message: &impl Debug) {
        self.push_at(SystemTime::now(), message);
    }

    fn push_at(&mut self, at: SystemTime, message: &impl Debug) {
        self.total += 1;
        if self.lines.len() == FAILURE_MESSAGES {
            self.lines.pop_front();
        }
        let text = debug_cut(message, FAILURE_MESSAGE_CHARS);
        self.lines
            .push_back(format!("{} #{} {text}", stamp(at), self.total));
    }

    /// The kept messages, oldest first, one per line.
    pub fn show(&self) -> String {
        if self.lines.is_empty() {
            return "(none received)\n".to_owned();
        }
        let mut text = String::new();
        if self.total > self.lines.len() {
            text.push_str(&format!(
                "(the last {} of {})\n",
                self.lines.len(),
                self.total
            ));
        }
        for line in &self.lines {
            text.push_str(line);
            text.push('\n');
        }
        text
    }
}

/// A failed wait, for its panic message.
pub struct WaitFailure<'a> {
    /// What the wait wanted and what it got instead.
    pub what: &'a str,
    /// When the wait began, and how long it took.
    pub began: SystemTime,
    pub waited: Duration,
    /// The wait's limit, when it had one.
    pub limit: Option<Duration>,
    pub recent: &'a Recent,
    /// The test's own view of its connection and sessions.
    pub state: String,
    /// The server directory, when the test knows it: its files and logs.
    pub dir: Option<&'a Path>,
}

impl WaitFailure<'_> {
    pub fn report(&self) -> String {
        let limit = self
            .limit
            .map(|limit| format!(" of its {limit:?} limit"))
            .unwrap_or_default();
        let mut text = format!(
            "{}\nwaited {:?}{limit}, from {} to {}\n",
            self.what,
            self.waited,
            stamp(self.began),
            stamp(self.began + self.waited)
        );
        text.push_str("--- last messages received\n");
        text.push_str(&self.recent.show());
        if !self.state.is_empty() {
            text.push_str("--- state\n");
            text.push_str(&self.state);
            if !self.state.ends_with('\n') {
                text.push('\n');
            }
        }
        match self.dir {
            Some(dir) => {
                text.push_str(&format!("--- server directory {}\n", dir.display()));
                text.push_str(&directory_files(dir));
                text.push_str(&super::server_logs(dir));
            }
            None => text.push_str("(no server directory known: no files or logs)\n"),
        }
        text
    }
}

/// The directory's entries other than its logs, sorted: each file's name and
/// size, and for a fake agent's record (`*.received.jsonl`) what it got, in
/// order (each message's `method`, or `response <id>`): how far its script
/// went. A gate (`*.gate-N`) or mark (`*.reached-N`) is listed once it
/// exists, so once opened or reached.
pub fn directory_files(dir: &Path) -> String {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().extension().is_none_or(|ext| ext != "log"))
        .collect();
    entries.sort_by_key(|entry| entry.file_name());
    let mut text = String::new();
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let meta = entry.metadata().ok();
        if meta.as_ref().is_some_and(|meta| meta.is_dir()) {
            text.push_str(&format!("{name}/\n"));
            continue;
        }
        let size = meta.map(|meta| meta.len()).unwrap_or_default();
        text.push_str(&format!("{name} ({size} bytes)"));
        if name.ends_with(".received.jsonl") {
            let content = fs::read_to_string(entry.path()).unwrap_or_default();
            text.push_str(&format!(": {}", received(&content)));
        }
        text.push('\n');
    }
    text
}

/// What a fake agent's record says it received, in order: each message's
/// `method`, or `response <id>` for an answer to the agent's own request,
/// and `partial` for a line still being written.
pub fn received(record: &str) -> String {
    let summaries: Vec<String> = record
        .split_inclusive('\n')
        .map(|line| {
            if !line.ends_with('\n') {
                return "partial".to_owned();
            }
            match brindle_remote_protocol::serde_json::from_str::<Value>(line) {
                Ok(value) => match value.get("method").and_then(Value::as_str) {
                    Some(method) => method.to_owned(),
                    None => format!("response {}", value.get("id").unwrap_or(&Value::Null)),
                },
                Err(_) => "unreadable".to_owned(),
            }
        })
        .collect();
    if summaries.is_empty() {
        "nothing yet".to_owned()
    } else {
        summaries.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_shows_the_wait_the_last_messages_and_the_directory() {
        let dir = super::super::TempDir::new("report");
        fs::write(dir.path.join("core.log"), "1.000 core[1]: started\n").unwrap();
        fs::write(
            dir.path.join("agent.received.jsonl"),
            "{\"jsonrpc\":\"2.0\",\"id\":0,\"method\":\"initialize\"}\n{\"jsonrpc\":\"2.0\",\"id\":\"p1\",\"result\":{}}\n{\"jsonrpc\"",
        )
        .unwrap();
        fs::write(dir.path.join("agent.gate-1"), "").unwrap();

        let mut recent = Recent::default();
        let at = UNIX_EPOCH + Duration::from_millis(1_764_400_000_250);
        for n in 0..FAILURE_MESSAGES + 2 {
            recent.push_at(at, &format!("message {n}"));
        }
        recent.push_at(at, &"x".repeat(FAILURE_MESSAGE_CHARS + 5));
        let report = WaitFailure {
            what: "expected a message from the core, got TimedOut",
            began: UNIX_EPOCH + Duration::from_secs(1_764_400_000),
            waited: Duration::from_millis(30_002),
            limit: Some(Duration::from_secs(30)),
            recent: &recent,
            state: "session 1: agent=Ready".to_owned(),
            dir: Some(&dir.path),
        }
        .report();

        assert!(
            report.starts_with("expected a message from the core, got TimedOut\n"),
            "{report}"
        );
        assert!(
            report.contains(
                "waited 30.002s of its 30s limit, from 1764400000.000 to 1764400030.002\n"
            ),
            "{report}"
        );
        assert!(
            report.contains(&format!(
                "(the last {FAILURE_MESSAGES} of {})\n",
                FAILURE_MESSAGES + 3
            )),
            "{report}"
        );
        assert!(
            !report.contains("\"message 2\""),
            "only the last are kept: {report}"
        );
        assert!(
            report.contains("1764400000.250 #4 \"message 3\"\n"),
            "{report}"
        );
        let long = format!(
            "1764400000.250 #{} \"{}…\n",
            FAILURE_MESSAGES + 3,
            "x".repeat(FAILURE_MESSAGE_CHARS - 1)
        );
        assert!(report.contains(&long), "{report}");
        assert!(
            report.contains("--- state\nsession 1: agent=Ready\n"),
            "{report}"
        );
        assert!(report.contains("agent.gate-1 (0 bytes)\n"), "{report}");
        assert!(
            report.contains(": initialize, response \"p1\", partial\n"),
            "{report}"
        );
        assert!(
            report.contains("--- core.log (1 lines)\n1.000 core[1]: started\n"),
            "{report}"
        );
    }

    #[test]
    fn a_failure_without_a_directory_says_so() {
        let report = WaitFailure {
            what: "the core didn't close the connection",
            began: UNIX_EPOCH,
            waited: Duration::from_secs(1),
            limit: None,
            recent: &Recent::default(),
            state: String::new(),
            dir: None,
        }
        .report();
        assert_eq!(
            report,
            "the core didn't close the connection\nwaited 1s, from 0.000 to 1.000\n\
             --- last messages received\n(none received)\n\
             (no server directory known: no files or logs)\n"
        );
    }
}
