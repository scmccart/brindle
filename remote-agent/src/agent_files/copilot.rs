//! Copilot's event logs (OpenSpec change `agents-usage-copilot`, decisions
//! 3 to 5): where a session's log is, the sums of its
//! `session.usage_record` events, and where a read of it starts.
//!
//! A session's log is `<home>/session-state/<id>/events.jsonl`, `<id>` the
//! ACP session id and `<home>` `COPILOT_HOME` or `~/.copilot` (captures P1
//! and P2, Copilot CLI 1.0.124). Each turn appends one
//! `{"type": "session.usage_record", "data": {"usage": {…, "cost",
//! "aiCreditsStatus", "copilotUsage": {"totalNanoAiu", …}}}, "timestamp"}`
//! line, before the prompt's answer (capture P3); a `session/load` in a new
//! agent appends to the same file and replays no record (P1). The log holds
//! whole conversations, so only a line that mentions
//! `"session.usage_record"` is decoded, and only sums are kept.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use brindle_remote_protocol::serde_json::{self, Map, Number, Value};

/// A line longer than this is passed over undecoded: a usage record is
/// about 2 KiB, and a long line is a message or a tool's output.
pub const MAX_LINE: usize = 64 * 1024;

/// The most one read takes of a log; a read that stops short of the end it
/// saw is behind, and the next one goes on from where it stopped.
pub const MAX_READ: u64 = 64 * 1024 * 1024;

/// How much a read takes of the file at a time.
pub const CHUNK: usize = 1024 * 1024;

/// The longest `aiCreditsStatus` or `timestamp` kept, in bytes.
pub const MAX_TEXT: usize = 64;

/// Copilot's home for an agent with environment `env` and home
/// `agent_home` (the seam's `platform::agent_home`): `COPILOT_HOME` when it
/// is set, not empty and absolute (capture P2: it moves the whole home,
/// session state included), else `<home>/.copilot`. A relative
/// `COPILOT_HOME` is relative to a directory the server can't know for
/// certain, so it reads nothing (`None`), as a relative `CODEX_HOME` does.
/// `XDG_CONFIG_HOME` and `XDG_STATE_HOME` don't move it (`copilot help
/// environment`, 1.0.124).
pub fn copilot_home(env: &BTreeMap<String, String>, agent_home: Option<&Path>) -> Option<PathBuf> {
    match env.get("COPILOT_HOME").filter(|home| !home.is_empty()) {
        Some(home) => {
            let home = Path::new(home);
            home.is_absolute().then(|| home.to_path_buf())
        }
        None => agent_home.map(|home| home.join(".copilot")),
    }
}

/// The event log of ACP session `session_id` in Copilot's `home`:
/// `<home>/session-state/<id>/events.jsonl`, or `None` when the id isn't a
/// single file name (empty, `.` or `..`, or holding `/`, `\`, `:` or a
/// NUL), so an id from the agent never reads outside Copilot's folder
/// (`types R6`).
pub fn copilot_session_file(home: &Path, session_id: &str) -> Option<PathBuf> {
    let refused = session_id.is_empty()
        || session_id == "."
        || session_id == ".."
        || session_id.contains(['/', '\\', ':', '\0']);
    (!refused).then(|| home.join("session-state").join(session_id).join("events.jsonl"))
}

/// What a log's usage records add up to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sums {
    /// `copilotUsage.totalNanoAiu`, summed: billionths of an AI credit
    /// (capture P1), saturating.
    pub credits_nano: u64,
    /// `cost`, summed: the request multiplier (P1), so premium requests.
    pub cost: f64,
    /// Usage records read.
    pub records: u64,
    /// The newest record's `aiCreditsStatus`, when one was readable.
    pub status: Option<String>,
    /// The newest record's `timestamp`, when one was readable.
    pub timestamp: Option<String>,
    /// The records' tokens, each kind summed as reported, absent until a
    /// record reports it (`agents-usage-ledger`, decision 6).
    pub tokens: Tokens,
    /// The newest record's `model`, when one was readable.
    pub model: Option<String>,
    /// Records with any field that couldn't be read.
    pub odd: u64,
}

/// A usage record's tokens, summed: `inputTokens` (which holds the cached
/// input, as Copilot counts it), `outputTokens`, `cacheReadTokens`,
/// `cacheWriteTokens` and `reasoningTokens`, each saturating.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cache_read: Option<u64>,
    pub cache_write: Option<u64>,
    pub thinking: Option<u64>,
}

impl Tokens {
    /// Each kind's key in the entry and in a record, and its sum.
    fn kinds(&mut self) -> [(&'static str, &'static str, &mut Option<u64>); 5] {
        [
            ("input", "inputTokens", &mut self.input),
            ("output", "outputTokens", &mut self.output),
            ("cache_read", "cacheReadTokens", &mut self.cache_read),
            ("cache_write", "cacheWriteTokens", &mut self.cache_write),
            ("thinking", "reasoningTokens", &mut self.thinking),
        ]
    }
}

impl Sums {
    /// What the conversation keeps under `copilot`: `credits_nano`,
    /// `cost`, `records`, then `status`, `timestamp`, `tokens` (each kind
    /// reported), `model` and `odd` when set; `cost` left out when the sum
    /// isn't finite. Bounded by construction: eight numbers and three
    /// strings of at most [`MAX_TEXT`].
    pub fn entry(&self) -> Map<String, Value> {
        let mut entry = Map::new();
        entry.insert("credits_nano".into(), Value::from(self.credits_nano));
        if let Some(cost) = Number::from_f64(self.cost) {
            entry.insert("cost".into(), Value::Number(cost));
        }
        entry.insert("records".into(), Value::from(self.records));
        if let Some(status) = &self.status {
            entry.insert("status".into(), Value::from(status.as_str()));
        }
        if let Some(timestamp) = &self.timestamp {
            entry.insert("timestamp".into(), Value::from(timestamp.as_str()));
        }
        let mut tokens = self.tokens.clone();
        let tokens: Map<String, Value> = tokens
            .kinds()
            .into_iter()
            .filter_map(|(key, _, sum)| sum.map(|sum| (key.to_owned(), Value::from(sum))))
            .collect();
        if !tokens.is_empty() {
            entry.insert("tokens".into(), Value::Object(tokens));
        }
        if let Some(model) = &self.model {
            entry.insert("model".into(), Value::from(model.as_str()));
        }
        if self.odd > 0 {
            entry.insert("odd".into(), Value::from(self.odd));
        }
        entry
    }

    /// Adds the record on `line`, when it is one: a JSON object whose
    /// `type` is `session.usage_record`. Every other line adds nothing.
    fn add(&mut self, line: &[u8]) {
        let Ok(Value::Object(record)) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        if record.get("type").and_then(Value::as_str) != Some("session.usage_record") {
            return;
        }
        self.records = self.records.saturating_add(1);
        let usage = record.get("data").and_then(|data| data.get("usage"));
        let field = |name: &str| usage.and_then(|usage| usage.get(name));
        let credits = field("copilotUsage").and_then(|copilot| copilot.get("totalNanoAiu")).and_then(Value::as_u64);
        let cost = field("cost").and_then(Value::as_f64).filter(|cost| cost.is_finite());
        let text = |value: Option<&Value>| value.and_then(Value::as_str).filter(|text| text.len() <= MAX_TEXT).map(str::to_owned);
        let status = text(field("aiCreditsStatus"));
        let timestamp = text(record.get("timestamp"));
        let mut odd = credits.is_none() || cost.is_none() || status.is_none() || timestamp.is_none();
        // The tokens and model: absent ones add nothing and aren't odd
        // (a record before `agents-usage-ledger` read none), one of
        // another shape is.
        for (_, name, sum) in self.tokens.kinds() {
            match field(name) {
                None | Some(Value::Null) => {}
                Some(value) => match value.as_u64() {
                    Some(count) => *sum = Some(sum.unwrap_or(0).saturating_add(count)),
                    None => odd = true,
                },
            }
        }
        match field("model") {
            None | Some(Value::Null) => {}
            model @ Some(_) => match text(model) {
                Some(model) => self.model = Some(model),
                None => odd = true,
            },
        }
        if let Some(credits) = credits {
            self.credits_nano = self.credits_nano.saturating_add(credits);
        }
        if let Some(cost) = cost {
            self.cost += cost;
        }
        if status.is_some() {
            self.status = status;
        }
        if timestamp.is_some() {
            self.timestamp = timestamp;
        }
        if odd {
            self.odd = self.odd.saturating_add(1);
        }
    }
}

/// Reads a log's lines as they come, in pieces of any size: complete lines
/// that mention `"session.usage_record"` are decoded into [`Sums`], a
/// partial last line waits for the next piece, and a line past
/// [`MAX_LINE`] is passed over undecoded, never buffered. Never panics, on
/// any bytes (`railway R5`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scanner {
    partial: Vec<u8>,
    skipping: bool,
    sums: Sums,
}

impl Scanner {
    /// The sums of the complete lines fed so far.
    pub fn sums(&self) -> &Sums {
        &self.sums
    }

    /// Feeds the next bytes of the log.
    pub fn feed(&mut self, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            let end = bytes.iter().position(|byte| *byte == b'\n');
            let piece = end.map_or(bytes, |end| &bytes[..end]);
            if !self.skipping {
                if self.partial.len() + piece.len() > MAX_LINE {
                    self.partial.clear();
                    self.skipping = true;
                } else {
                    self.partial.extend_from_slice(piece);
                }
            }
            let Some(end) = end else {
                return;
            };
            if !self.skipping {
                let line = std::mem::take(&mut self.partial);
                self.line(line.strip_suffix(b"\r").unwrap_or(&line));
            }
            self.skipping = false;
            bytes = &bytes[end + 1..];
        }
    }

    fn line(&mut self, line: &[u8]) {
        const NEEDLE: &[u8] = b"\"session.usage_record\"";
        if line.windows(NEEDLE.len()).any(|window| window == NEEDLE) {
            self.sums.add(line);
        }
    }
}

/// Where the last read of a session's log stopped: its path, how many
/// bytes were fed, and the scanner they were fed to. Kept by the core in
/// memory, so a new core reads from the start.
#[derive(Debug, Clone, PartialEq)]
pub struct Cursor {
    pub path: PathBuf,
    pub offset: u64,
    pub scanner: Scanner,
}

/// Where a read begins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// Where the last one stopped.
    From(u64),
    /// From the start, with nothing summed.
    Over,
}

impl Cursor {
    /// A cursor at the start of the log at `path`.
    pub fn new(path: PathBuf) -> Cursor {
        Cursor {
            path,
            offset: 0,
            scanner: Scanner::default(),
        }
    }

    /// Where a read of the log at `path`, now `len` bytes long, begins:
    /// where this one stopped when it is the same path and the file hasn't
    /// shrunk, else over (another file, or one replaced or truncated).
    pub fn start(&self, path: &Path, len: u64) -> Start {
        if self.path == path && len >= self.offset { Start::From(self.offset) } else { Start::Over }
    }

    /// The cursor a read of the log at `path`, `len` bytes long, goes on
    /// from: `kept` when [`Cursor::start`] says so, else a new one.
    pub fn resume(kept: Option<Cursor>, path: &Path, len: u64) -> Cursor {
        match kept {
            Some(kept) if kept.start(path, len) != Start::Over => kept,
            Some(_) | None => Cursor::new(path.to_path_buf()),
        }
    }

    /// Feeds `bytes`, the next ones after [`Cursor::offset`].
    pub fn feed(&mut self, bytes: &[u8]) {
        self.scanner.feed(bytes);
        self.offset = self.offset.saturating_add(bytes.len() as u64);
    }

    /// How a read that began at `from`, of a log `len` bytes long when
    /// opened, ended with this cursor. `gave_out` says a read returned
    /// nothing before `len`: that is the end of what can be read (a file
    /// that shrank, or one that reports more than it holds, such as a
    /// link to a sysfs or FUSE file), not a bound. Behind only when the
    /// read stopped short of `len` at a bound ([`MAX_READ`] or the time)
    /// and moved forward, so a read that goes on as the session's next
    /// always makes progress (`process R8`).
    pub fn ending(&self, from: u64, len: u64, gave_out: bool) -> Ending {
        if !gave_out && self.offset < len && self.offset > from {
            Ending::Behind
        } else if self.scanner.sums().records == 0 {
            Ending::NoRecords
        } else {
            Ending::Found
        }
    }
}

/// How a read of a session's log ended ([`Cursor::ending`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// Read to its end: the sums are the whole log's.
    Found,
    /// Read to its end, with no usage record in it.
    NoRecords,
    /// Stopped at a bound, after some progress: the next read goes on.
    Behind,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Capture P1: the three `session.usage_record` lines of one
    /// conversation's `events.jsonl` (Copilot CLI 1.0.124, Copilot Free),
    /// redacted. Copilot's own `/usage` said 0.21 AI credits after the
    /// first two and 0.23 after the third.
    const P1: &str = include_str!("../../tests/fixtures/agent-files/copilot/copilot-1.0.124-usage-records.jsonl");

    fn env(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    fn sums_of(bytes: &[u8]) -> Sums {
        let mut scanner = Scanner::default();
        scanner.feed(bytes);
        scanner.sums().clone()
    }

    fn record(nano: &str, cost: &str, stamp: &str) -> String {
        format!(
            r#"{{"type":"session.usage_record","data":{{"usage":{{"model":"m","aiCreditsStatus":"complete","copilotUsage":{{"tokenDetails":[],"totalNanoAiu":{nano}}},"cost":{cost}}}}},"id":"x","timestamp":"{stamp}"}}"#
        ) + "\n"
    }

    #[cfg(unix)]
    const ABSOLUTE: &str = "/srv/copilot";
    #[cfg(windows)]
    const ABSOLUTE: &str = r"C:\copilot";

    #[test]
    fn the_home_is_copilot_home_else_dot_copilot_in_the_agents_home() {
        let home = Path::new(ABSOLUTE).join("home");
        assert_eq!(copilot_home(&env(&[("COPILOT_HOME", ABSOLUTE)]), Some(&home)), Some(PathBuf::from(ABSOLUTE)));
        let dot = Some(home.join(".copilot"));
        assert_eq!(copilot_home(&env(&[("COPILOT_HOME", "")]), Some(&home)), dot);
        assert_eq!(copilot_home(&env(&[]), Some(&home)), dot);
        assert_eq!(copilot_home(&env(&[("XDG_STATE_HOME", ABSOLUTE)]), Some(&home)), dot, "XDG doesn't move it");
        assert_eq!(copilot_home(&env(&[]), None), None);
        assert_eq!(copilot_home(&env(&[("COPILOT_HOME", "copilot")]), Some(&home)), None, "relative to what?");
        assert!(copilot_home(&env(&[("COPILOT_HOME", ABSOLUTE)]), None).is_some(), "set: no home needed");
    }

    #[test]
    fn the_log_is_named_by_a_session_id_that_is_one_file_name() {
        let home = Path::new(ABSOLUTE);
        let id = "00000000-0000-4000-8000-000000000001";
        assert_eq!(
            copilot_session_file(home, id),
            Some(home.join("session-state").join(id).join("events.jsonl"))
        );
        for refused in ["", ".", "..", "a/b", r"a\b", "c:x", "a\0b", "../x", "/etc"] {
            assert_eq!(copilot_session_file(home, refused), None, "{refused:?}");
        }
        assert!(copilot_session_file(home, "...").is_some(), "three dots is a name");
    }

    #[test]
    fn capture_p1s_records_sum_to_copilots_own_total() {
        let sums = sums_of(P1.as_bytes());
        // 179,850,000 + 29,146,000 + 21,290,000: `/usage` read 0.23.
        assert_eq!(sums.credits_nano, 230_286_000);
        assert_eq!(sums.cost, 3.0);
        assert_eq!(sums.records, 3);
        assert_eq!(sums.status.as_deref(), Some("complete"));
        assert_eq!(sums.timestamp.as_deref(), Some("2026-12-11T14:40:41.988Z"));
        assert_eq!(sums.odd, 0);
        // The first two, before the continue: `/usage` read 0.21.
        let two: String = P1.lines().take(2).map(|line| format!("{line}\n")).collect();
        assert_eq!(sums_of(two.as_bytes()).credits_nano, 208_996_000);
        // The tokens as reported, and the newest model
        // (`agents-usage-ledger`, decision 6).
        assert_eq!(sums.tokens, Tokens {
            input: Some(54_288),
            output: Some(15),
            cache_read: Some(34_816),
            cache_write: Some(0),
            thinking: Some(0),
        });
        assert_eq!(sums.model.as_deref(), Some("mai-code-2-flash"));
        let entry = sums.entry();
        assert_eq!(Value::Object(entry), serde_json::json!({
            "credits_nano": 230_286_000_u64, "cost": 3.0, "records": 3,
            "status": "complete", "timestamp": "2026-12-11T14:40:41.988Z",
            "tokens": {"input": 54_288, "output": 15, "cache_read": 34_816, "cache_write": 0, "thinking": 0},
            "model": "mai-code-2-flash"}));
    }

    #[test]
    fn tokens_absent_add_nothing_and_of_another_shape_are_odd() {
        // `record`'s lines report no tokens: none kept, none odd.
        let sums = sums_of(record("1", "1", "t").as_bytes());
        assert_eq!((sums.tokens.clone(), sums.model.as_deref(), sums.odd), (Tokens::default(), Some("m"), 0));
        assert!(sums.entry().get("tokens").is_none());
        let with = |fields: &str| record("1", "1", "t").replace(r#""model":"m","#, fields);
        let sums = sums_of(with(r#""model":"n","inputTokens":5,"outputTokens":null,"#).as_bytes());
        assert_eq!((sums.tokens.input, sums.tokens.output, sums.odd), (Some(5), None, 0));
        assert_eq!(sums.entry()["tokens"], serde_json::json!({"input": 5}));
        let sums = sums_of(with(r#""model":7,"inputTokens":-5,"#).as_bytes());
        assert_eq!((sums.tokens.input, sums.model, sums.odd), (None, None, 1));
        // The newest readable model; the sum saturates.
        let bytes = with(r#""model":"a","inputTokens":18446744073709551615,"#) + &with(r#""model":"b","inputTokens":9,"#);
        let sums = sums_of(bytes.as_bytes());
        assert_eq!((sums.tokens.input, sums.model.as_deref()), (Some(u64::MAX), Some("b")));
    }

    #[test]
    fn any_split_of_the_bytes_sums_the_same() {
        let all = P1.as_bytes();
        let whole = sums_of(all);
        for cut in 0..=all.len() {
            let mut scanner = Scanner::default();
            scanner.feed(&all[..cut]);
            scanner.feed(&all[cut..]);
            assert_eq!(scanner.sums(), &whole, "cut at {cut}");
        }
    }

    #[test]
    fn a_line_still_being_written_counts_once_complete() {
        let line = record("500000000", "1", "t1");
        let (head, tail) = line.split_at(line.len() - 10);
        let mut scanner = Scanner::default();
        scanner.feed(head.as_bytes());
        assert_eq!(scanner.sums().records, 0, "not yet");
        scanner.feed(tail.as_bytes());
        assert_eq!(scanner.sums().records, 1);
        assert_eq!(scanner.sums().credits_nano, 500_000_000);
        scanner.feed(b"");
        assert_eq!(scanner.sums().records, 1, "once");
        // With a CR before the line feed, too.
        let crlf = line.replace('\n', "\r\n");
        assert_eq!(sums_of(crlf.as_bytes()).records, 1);
    }

    #[test]
    fn a_long_line_is_passed_over() {
        let long = format!(
            r#"{{"type":"tool.output","text":"\"session.usage_record\" {}"}}"#,
            "x".repeat(200 * 1024)
        );
        let long_record = format!(
            r#"{{"type":"session.usage_record","pad":"{}","data":{{"usage":{{"copilotUsage":{{"totalNanoAiu":9}},"cost":9}}}}}}"#,
            "x".repeat(MAX_LINE)
        );
        let bytes = format!("{}{long}\n{long_record}\n{}", record("1", "1", "t1"), record("2", "1", "t2"));
        let sums = sums_of(bytes.as_bytes());
        assert_eq!((sums.records, sums.credits_nano), (2, 3));
        // Fed a byte at a time, the long line is never buffered.
        let mut scanner = Scanner::default();
        for byte in bytes.as_bytes() {
            scanner.feed(std::slice::from_ref(byte));
            assert!(scanner.partial.len() <= MAX_LINE);
        }
        assert_eq!(scanner.sums(), &sums);
    }

    #[test]
    fn a_field_of_another_shape_adds_nothing_and_is_odd() {
        for nano in [r#""many""#, "-5", "1.5", "null"] {
            let sums = sums_of(record(nano, "1", "t").as_bytes());
            assert_eq!((sums.records, sums.credits_nano, sums.cost, sums.odd), (1, 0, 1.0, 1), "{nano}");
        }
        let sums = sums_of(record("7", r#""1""#, "t").as_bytes());
        assert_eq!((sums.credits_nano, sums.cost, sums.odd), (7, 0.0, 1));
        // No usage at all: a record, every field odd, counted once.
        let bare = sums_of(b"{\"type\":\"session.usage_record\",\"data\":7}\n");
        assert_eq!((bare.records, bare.odd, bare.status, bare.timestamp), (1, 1, None, None));
        // A status or time past `MAX_TEXT` is dropped, the earlier kept.
        let long = "s".repeat(MAX_TEXT + 1);
        let bytes = record("1", "1", "t1") + &record("1", "1", &long).replace("complete", &long);
        let sums = sums_of(bytes.as_bytes());
        assert_eq!((sums.status.as_deref(), sums.timestamp.as_deref(), sums.odd), (Some("complete"), Some("t1"), 1));
    }

    #[test]
    fn other_lines_add_nothing() {
        for line in [
            r#"not json "session.usage_record""#,
            r#"["session.usage_record"]"#,
            r#"{"type":"user.message","data":{"content":"\"session.usage_record\""}}"#,
            r#"{"type":"assistant.message","data":{"content":"{\"type\":\"session.usage_record\"}"}}"#,
            r#"{"type":["session.usage_record"]}"#,
            "\u{0}\u{ff}\"session.usage_record\"",
        ] {
            assert_eq!(sums_of(format!("{line}\n").as_bytes()), Sums::default(), "{line}");
        }
        let bad_utf8 = [b"\xff\xfe\"session.usage_record\"\n".as_slice(), record("4", "1", "t").as_bytes()].concat();
        assert_eq!(sums_of(&bad_utf8).credits_nano, 4);
        assert_eq!(sums_of(b"\n\n"), Sums::default());
    }

    #[test]
    fn the_credits_saturate_and_a_cost_that_isnt_finite_is_left_out() {
        let bytes = record(&u64::MAX.to_string(), "1e308", "t") + &record("5", "1e308", "t");
        let sums = sums_of(bytes.as_bytes());
        assert_eq!(sums.credits_nano, u64::MAX);
        assert!(sums.cost.is_infinite());
        let entry = sums.entry();
        assert!(entry.get("cost").is_none(), "{entry:?}");
        assert_eq!(entry["credits_nano"], u64::MAX);
        // An empty sum keeps the three numbers only.
        assert_eq!(Value::Object(Sums::default().entry()), serde_json::json!({"credits_nano": 0, "cost": 0.0, "records": 0}));
        let odd = Sums { odd: 2, ..Sums::default() };
        assert_eq!(odd.entry()["odd"], 2);
    }

    #[test]
    fn a_read_goes_on_from_the_cursor_unless_the_file_changed() {
        let path = Path::new(ABSOLUTE).join("events.jsonl");
        let mut cursor = Cursor::new(path.clone());
        cursor.feed(record("1", "1", "t1").as_bytes());
        let at = cursor.offset;
        assert_eq!(cursor.start(&path, at), Start::From(at), "nothing new");
        assert_eq!(cursor.start(&path, at + 100), Start::From(at), "appended");
        assert_eq!(cursor.start(&path, at - 1), Start::Over, "shorter: replaced or truncated");
        assert_eq!(cursor.start(&path.with_file_name("other.jsonl"), at), Start::Over, "another file");
        // `resume`: the kept cursor, or a new one at the start.
        assert_eq!(Cursor::resume(Some(cursor.clone()), &path, at + 5), cursor);
        assert_eq!(Cursor::resume(Some(cursor.clone()), &path, 0), Cursor::new(path.clone()));
        assert_eq!(Cursor::resume(None, &path, at), Cursor::new(path.clone()));
        // Going on adds only what was appended.
        cursor.feed(record("2", "1", "t2").as_bytes());
        assert_eq!((cursor.scanner.sums().credits_nano, cursor.scanner.sums().records), (3, 2));
    }

    #[test]
    fn a_read_is_behind_only_when_a_bound_stopped_it_after_progress() {
        let path = Path::new(ABSOLUTE).join("events.jsonl");
        let empty = Cursor::new(path.clone());
        let mut summed = Cursor::new(path);
        summed.feed(record("1", "1", "t1").as_bytes());
        let at = summed.offset;
        // Read to the length it had when opened: the end.
        assert_eq!(summed.ending(0, at, false), Ending::Found);
        assert_eq!(empty.ending(0, 0, false), Ending::NoRecords);
        // Stopped short at a bound, having read some: behind.
        assert_eq!(summed.ending(0, at + 100, false), Ending::Behind);
        // A file that reports more than it holds (a link to a sysfs or
        // FUSE file): the read gives out before its length, and each read
        // after it would too. That is the end, never behind, so no read
        // goes on as the next without progress.
        assert_eq!(summed.ending(at, at + 4096, true), Ending::Found);
        assert_eq!(empty.ending(0, 4096, true), Ending::NoRecords);
        assert_eq!(summed.ending(0, at + 4096, true), Ending::Found, "gave out after some progress");
        // No progress at all, whatever stopped it: not behind either.
        assert_eq!(summed.ending(at, at + 100, false), Ending::Found);
        assert_eq!(empty.ending(0, 100, false), Ending::NoRecords);
    }

    /// A fixed-seed xorshift, so the fuzz run is the same every time.
    struct XorShift(u64);

    impl XorShift {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }

        fn below(&mut self, n: usize) -> usize {
            usize::try_from(self.next() % (n.max(1) as u64)).unwrap_or(0)
        }
    }

    /// Random bytes spliced with P1's records and noise never panic, and
    /// any three-way split sums as the whole does.
    #[test]
    fn no_bytes_make_the_scanner_panic_or_split_differently() {
        let mut rng = XorShift(0x5eed_c0de_9abc_def0);
        let pieces: [&[u8]; 7] = [b"\n", b"\"session.usage_record\"", b"{", b"}", b"\r", P1.as_bytes(), b"\"totalNanoAiu\":"];
        for _ in 0..3000 {
            let mut bytes = Vec::new();
            for _ in 0..rng.below(12) {
                match rng.below(3) {
                    0 => bytes.extend((0..rng.below(40)).map(|_| rng.next() as u8)),
                    _ => bytes.extend_from_slice(pieces[rng.below(pieces.len())]),
                }
            }
            let whole = sums_of(&bytes);
            let first = rng.below(bytes.len() + 1);
            let second = first + rng.below(bytes.len() - first + 1);
            let mut scanner = Scanner::default();
            scanner.feed(&bytes[..first]);
            scanner.feed(&bytes[first..second]);
            scanner.feed(&bytes[second..]);
            assert_eq!(scanner.sums(), &whole);
        }
        let all = P1.as_bytes();
        for cut in 0..all.len() {
            let _ = sums_of(&all[cut..]);
        }
    }
}
