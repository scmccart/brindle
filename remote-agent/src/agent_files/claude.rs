//! Claude Code's transcripts (OpenSpec change `agents-usage-ledger`,
//! design decision 7): where a conversation's transcript is, and the sums
//! of the usage its responses record.
//!
//! A conversation's transcript is `<home>/projects/<folder>/<id>.jsonl`,
//! `<id>` the ACP session id, `<folder>` the conversation's working
//! directory with every character but an ASCII letter or digit replaced by
//! `-`, and `<home>` `CLAUDE_CONFIG_DIR` or `~/.claude` (capture U1,
//! claude-agent-acp 0.117.1 and Claude Code 2.1.341: the folder rule held
//! for a Windows path with a drive, spaces, a dot and an underscore, and a
//! continue in a new agent appended to the same file). Each response is a
//! line `{"type": "assistant", "requestId", "timestamp", "message":
//! {"model", "usage": {…}}}`; a response may be written over several
//! lines that carry the same `requestId` (U1's took one line each), so the
//! newest request's figures are held pending and replaced while its id
//! repeats, and an id seen among the last [`RECENT`] committed is skipped:
//! a request counts once. Only a line that mentions both `"requestId"`
//! and `"usage"` is decoded, and only sums are kept: nothing of messages,
//! tool output or paths.

use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::{Path, PathBuf};

use brindle_remote_protocol::serde_json::{self, Map, Value};

use super::forward::{self, Lines, Scan};

/// A line longer than this is passed over undecoded. A response's line
/// carries its content beside its usage (U1's were about 1.5 KiB, a long
/// answer or a tool's input more), so the bound is wider than Copilot's
/// record bound; a longer line is one large write's, and its request goes
/// uncounted in the transcript's sums (the prompt answers carry the tokens).
pub const MAX_LINE: usize = 128 * 1024;

/// The most models kept apart; the rest are summed under [`OTHER`].
pub const MAX_MODELS: usize = 8;

/// The models past [`MAX_MODELS`], and a response that names none.
pub const OTHER: &str = "other";

/// How many committed requests' ids are remembered, so a request whose
/// lines come apart is still counted once.
pub const RECENT: usize = 256;

/// The longest model or `timestamp` kept, in bytes.
pub const MAX_TEXT: usize = 64;

/// Where Claude's forward read goes on from.
pub type Cursor = forward::Cursor<Scanner>;

/// Claude's home for an agent with environment `env` and home
/// `agent_home` (the seam's `platform::agent_home`): `CLAUDE_CONFIG_DIR`
/// when it is set, not empty and absolute (capture U1: it moves the
/// transcripts, `<config>/projects/<folder>/<id>.jsonl`), else
/// `<home>/.claude`. A relative one is relative to a directory the server
/// can't know for certain, so it reads nothing (`None`), as a relative
/// `CODEX_HOME` does.
pub fn claude_home(env: &BTreeMap<String, String>, agent_home: Option<&Path>) -> Option<PathBuf> {
    match env.get("CLAUDE_CONFIG_DIR").filter(|home| !home.is_empty()) {
        Some(home) => {
            let home = Path::new(home);
            home.is_absolute().then(|| home.to_path_buf())
        }
        None => agent_home.map(|home| home.join(".claude")),
    }
}

/// The folder of `projects/` that holds the transcripts of conversations
/// working in `cwd`: every character but an ASCII letter or digit replaced
/// by `-` (U1: `C:\Users\…\brindle usage.ledger-a22n_f7a` is
/// `C--Users-…-brindle-usage-ledger-a22n-f7a`). Claude Code replaces each
/// UTF-16 unit, so a character beyond the Basic Multilingual Plane becomes
/// two. A folder that doesn't match is found by the core's look through
/// `projects/`.
pub fn claude_project_folder(cwd: &str) -> String {
    cwd.chars()
        .flat_map(|c| {
            let kept = c.is_ascii_alphanumeric().then_some(c);
            let dashes = if kept.is_some() { 0 } else { c.len_utf16() };
            kept.into_iter().chain(std::iter::repeat_n('-', dashes))
        })
        .collect()
}

/// The transcript's file name for ACP session `session_id`,
/// `<id>.jsonl`, or `None` when the id isn't a single file name
/// ([`super::one_file_name`], `types R6`).
pub fn transcript_name(session_id: &str) -> Option<String> {
    super::one_file_name(session_id).then(|| format!("{session_id}.jsonl"))
}

/// The transcript of ACP session `session_id`, working in `cwd`, in
/// Claude's `home`: `<home>/projects/<folder>/<id>.jsonl`, or `None` when
/// the id isn't a single file name, so an id from the agent never reads
/// outside Claude's folder.
pub fn claude_transcript(home: &Path, cwd: &str, session_id: &str) -> Option<PathBuf> {
    let name = transcript_name(session_id)?;
    Some(home.join("projects").join(claude_project_folder(cwd)).join(name))
}

/// One model's sums, each kind absent until a response reports it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelSums {
    /// Requests counted under this model.
    pub requests: u64,
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cache_read: Option<u64>,
    pub cache_write_5m: Option<u64>,
    pub cache_write_1h: Option<u64>,
    pub thinking: Option<u64>,
    pub web_search: Option<u64>,
    pub web_fetch: Option<u64>,
}

impl ModelSums {
    /// Each kind's key in the entry, and its sum.
    fn kinds(&self) -> [(&'static str, Option<u64>); 8] {
        [
            ("input", self.input),
            ("output", self.output),
            ("cache_read", self.cache_read),
            ("cache_write_5m", self.cache_write_5m),
            ("cache_write_1h", self.cache_write_1h),
            ("thinking", self.thinking),
            ("web_search", self.web_search),
            ("web_fetch", self.web_fetch),
        ]
    }

    fn add(&mut self, other: &ModelSums) {
        self.requests = self.requests.saturating_add(other.requests);
        let pairs = [
            (&mut self.input, other.input),
            (&mut self.output, other.output),
            (&mut self.cache_read, other.cache_read),
            (&mut self.cache_write_5m, other.cache_write_5m),
            (&mut self.cache_write_1h, other.cache_write_1h),
            (&mut self.thinking, other.thinking),
            (&mut self.web_search, other.web_search),
            (&mut self.web_fetch, other.web_fetch),
        ];
        for (sum, value) in pairs {
            if let Some(value) = value {
                *sum = Some(sum.unwrap_or(0).saturating_add(value));
            }
        }
    }
}

/// What a transcript's responses add up to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sums {
    /// Requests counted.
    pub requests: u64,
    /// Each model's sums, at most [`MAX_MODELS`] and [`OTHER`].
    pub models: BTreeMap<String, ModelSums>,
    /// The newest response's `timestamp`, when one was readable.
    pub timestamp: Option<String>,
    /// Responses with any field that couldn't be read.
    pub odd: u64,
}

impl Sums {
    /// What the conversation keeps under `claude`: `requests`, `models`
    /// (each model's `requests` and the kinds reported), then `timestamp`
    /// and `odd` when set. Bounded by construction: at most nine models of
    /// nine numbers, their names and the time at most [`MAX_TEXT`].
    pub fn entry(&self) -> Map<String, Value> {
        let mut entry = Map::new();
        entry.insert("requests".into(), Value::from(self.requests));
        let models: Map<String, Value> = self
            .models
            .iter()
            .map(|(model, sums)| {
                let mut kept = Map::new();
                kept.insert("requests".into(), Value::from(sums.requests));
                for (key, sum) in sums.kinds() {
                    if let Some(sum) = sum {
                        kept.insert(key.into(), Value::from(sum));
                    }
                }
                (model.clone(), Value::Object(kept))
            })
            .collect();
        entry.insert("models".into(), Value::Object(models));
        if let Some(timestamp) = &self.timestamp {
            entry.insert("timestamp".into(), Value::from(timestamp.as_str()));
        }
        if self.odd > 0 {
            entry.insert("odd".into(), Value::from(self.odd));
        }
        entry
    }

    fn add(&mut self, request: &Request) {
        self.requests = self.requests.saturating_add(1);
        let named = self.models.keys().filter(|model| *model != OTHER).count();
        let key = if self.models.contains_key(&request.model) || named < MAX_MODELS {
            request.model.clone()
        } else {
            OTHER.to_owned()
        };
        self.models.entry(key).or_default().add(&request.figures);
        if request.timestamp.is_some() {
            self.timestamp.clone_from(&request.timestamp);
        }
        if request.odd {
            self.odd = self.odd.saturating_add(1);
        }
    }
}

/// One response's figures, as the newest line of its request said them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Request {
    /// A hash of its `requestId`: the ids are kept bounded.
    id: u64,
    model: String,
    figures: ModelSums,
    timestamp: Option<String>,
    odd: bool,
}

impl Request {
    /// The response on `line`, when it is one: a JSON object with a string
    /// `requestId` and an object `message.usage`.
    fn of(line: &[u8]) -> Option<Request> {
        let Ok(Value::Object(record)) = serde_json::from_slice::<Value>(line) else {
            return None;
        };
        let id = record.get("requestId")?.as_str()?;
        let message = record.get("message")?;
        let usage = message.get("usage")?.as_object()?;
        let odd = Cell::new(false);
        let number = |value: Option<&Value>| match value {
            None | Some(Value::Null) => None,
            Some(value) => {
                let count = value.as_u64();
                if count.is_none() {
                    odd.set(true);
                }
                count
            }
        };
        let field = |name: &str| usage.get(name);
        let inner = |outer: &str, name: &str| usage.get(outer).and_then(|outer| outer.get(name));
        let (cache_write_5m, cache_write_1h) = match usage.get("cache_creation") {
            Some(Value::Object(_)) => (
                number(inner("cache_creation", "ephemeral_5m_input_tokens")),
                number(inner("cache_creation", "ephemeral_1h_input_tokens")),
            ),
            // Without the split, the whole is the default five minutes'.
            None | Some(Value::Null) => (number(field("cache_creation_input_tokens")), None),
            Some(_) => {
                odd.set(true);
                (None, None)
            }
        };
        let figures = ModelSums {
            requests: 1,
            input: number(field("input_tokens")),
            output: number(field("output_tokens")),
            cache_read: number(field("cache_read_input_tokens")),
            cache_write_5m,
            cache_write_1h,
            thinking: number(inner("output_tokens_details", "thinking_tokens")),
            web_search: number(inner("server_tool_use", "web_search_requests")),
            web_fetch: number(inner("server_tool_use", "web_fetch_requests")),
        };
        let text = |value: Option<&Value>| value.and_then(Value::as_str).filter(|text| text.len() <= MAX_TEXT).map(str::to_owned);
        let model = text(message.get("model"));
        let timestamp = text(record.get("timestamp"));
        let odd = odd.get() || model.is_none() || timestamp.is_none();
        let mut hasher = DefaultHasher::new();
        id.hash(&mut hasher);
        Some(Request {
            id: hasher.finish(),
            model: model.unwrap_or_else(|| OTHER.to_owned()),
            figures,
            timestamp,
            odd,
        })
    }
}

/// Reads a transcript's lines as they come, in pieces of any size: the
/// complete lines that mention `"requestId"` and `"usage"` are decoded,
/// the newest request held pending while its id repeats, and its figures
/// committed into [`Sums`] when another id comes. A line past
/// [`MAX_LINE`] is passed over undecoded, never buffered. Never panics, on
/// any bytes (`railway R5`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scanner {
    lines: Lines,
    committed: Sums,
    pending: Option<Request>,
    recent: VecDeque<u64>,
}

impl Scanner {
    /// The sums of the complete lines fed so far, the pending request's
    /// figures included.
    pub fn sums(&self) -> Sums {
        let mut sums = self.committed.clone();
        if let Some(pending) = &self.pending {
            sums.add(pending);
        }
        sums
    }

    fn take(&mut self, request: Request) {
        match &self.pending {
            Some(pending) if pending.id == request.id => self.pending = Some(request),
            Some(_) | None if self.recent.contains(&request.id) => {}
            Some(_) | None => {
                if let Some(done) = self.pending.replace(request) {
                    self.committed.add(&done);
                    if self.recent.len() == RECENT {
                        self.recent.pop_front();
                    }
                    self.recent.push_back(done.id);
                }
            }
        }
    }
}

impl Scan for Scanner {
    fn feed(&mut self, bytes: &[u8]) {
        let mut found = Vec::new();
        self.lines.feed(bytes, MAX_LINE, |line| {
            if mentions(line, b"\"requestId\"")
                && mentions(line, b"\"usage\"")
                && let Some(request) = Request::of(line)
            {
                found.push(request);
            }
        });
        for request in found {
            self.take(request);
        }
    }

    fn records(&self) -> u64 {
        self.committed.requests.saturating_add(u64::from(self.pending.is_some()))
    }

    fn entry(&self) -> Map<String, Value> {
        self.sums().entry()
    }
}

fn mentions(line: &[u8], needle: &[u8]) -> bool {
    line.windows(needle.len()).any(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::json;

    use super::*;

    /// Capture U1: the four responses of one conversation's transcript
    /// (claude-agent-acp 0.117.1, Claude Code 2.1.341; two prompts, the
    /// second running a tool, then one more after a resume in a new
    /// agent), redacted.
    const U1: &str = include_str!("../../tests/fixtures/agent-files/claude/claude-code-2.1.341-usage.jsonl");

    fn env(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    fn sums_of(bytes: &[u8]) -> Sums {
        let mut scanner = Scanner::default();
        scanner.feed(bytes);
        scanner.sums()
    }

    /// A response line of request `id` on `model`.
    fn response(id: &str, model: &str, input: u64, output: u64) -> String {
        json!({"type": "assistant", "requestId": id, "timestamp": format!("t-{id}"),
               "message": {"model": model, "content": [{"type": "text", "text": "<redacted>"}],
                           "usage": {"input_tokens": input, "output_tokens": output, "cache_read_input_tokens": 0,
                                     "cache_creation_input_tokens": 0}}})
        .to_string()
            + "\n"
    }

    #[cfg(unix)]
    const ABSOLUTE: &str = "/srv/claude";
    #[cfg(windows)]
    const ABSOLUTE: &str = r"C:\claude";

    #[test]
    fn the_home_is_claude_config_dir_else_dot_claude_in_the_agents_home() {
        let home = Path::new(ABSOLUTE).join("home");
        let set = env(&[("CLAUDE_CONFIG_DIR", ABSOLUTE)]);
        assert_eq!(claude_home(&set, Some(&home)), Some(PathBuf::from(ABSOLUTE)));
        assert_eq!(claude_home(&set, None), Some(PathBuf::from(ABSOLUTE)), "set: no home needed");
        let dot = Some(home.join(".claude"));
        assert_eq!(claude_home(&env(&[("CLAUDE_CONFIG_DIR", "")]), Some(&home)), dot, "empty");
        assert_eq!(claude_home(&env(&[]), Some(&home)), dot, "unset");
        assert_eq!(claude_home(&env(&[]), None), None);
        assert_eq!(claude_home(&env(&[("CLAUDE_CONFIG_DIR", "claude")]), Some(&home)), None, "relative to what?");
    }

    /// U1's folder rule: a Linux path, the capture's Windows path (a
    /// drive, spaces, a dot and an underscore), and a path with a space
    /// and a dot.
    #[test]
    fn the_project_folder_replaces_all_but_letters_and_digits() {
        assert_eq!(claude_project_folder("/home/u/src/brindle"), "-home-u-src-brindle");
        assert_eq!(
            claude_project_folder(r"C:\Users\user\AppData\Local\Temp\brindle usage.ledger-a22n_f7a"),
            "C--Users-user-AppData-Local-Temp-brindle-usage-ledger-a22n-f7a"
        );
        assert_eq!(claude_project_folder("/w/my project.v2"), "-w-my-project-v2");
        assert_eq!(claude_project_folder("/w/é"), "-w--");
        assert_eq!(claude_project_folder("/w/\u{1f600}"), "-w---", "two UTF-16 units");
        assert_eq!(claude_project_folder(""), "");
    }

    #[test]
    fn the_transcript_is_named_by_a_session_id_that_is_one_file_name() {
        let home = Path::new(ABSOLUTE);
        let id = "8c66e1bb-6d76-4da2-8b46-bbce7ef74e35";
        assert_eq!(
            claude_transcript(home, "/w/a b", id),
            Some(home.join("projects").join("-w-a-b").join(format!("{id}.jsonl")))
        );
        for refused in ["", ".", "..", "a/b", r"a\b", "c:x", "a\0b", "../other", "/etc"] {
            assert_eq!(claude_transcript(home, "/w", refused), None, "{refused:?}");
            assert_eq!(transcript_name(refused), None, "{refused:?}");
        }
        assert_eq!(transcript_name("..."), Some("....jsonl".into()), "three dots is a name");
    }

    #[test]
    fn capture_u1s_responses_sum_by_model() {
        let sums = sums_of(U1.as_bytes());
        assert_eq!(sums.requests, 4);
        assert_eq!(sums.odd, 0);
        assert_eq!(sums.timestamp.as_deref(), Some("2026-12-13T16:35:58.588Z"));
        let opus = ModelSums {
            requests: 4,
            input: Some(12),
            output: Some(168),
            cache_read: Some(120_384),
            cache_write_5m: Some(0),
            cache_write_1h: Some(74_157),
            thinking: Some(0),
            web_search: Some(0),
            web_fetch: Some(0),
        };
        assert_eq!(sums.models, BTreeMap::from([("claude-opus-5-5".to_owned(), opus)]));
        assert_eq!(
            Value::Object(sums.entry()),
            json!({"requests": 4, "timestamp": "2026-12-13T16:35:58.588Z",
                   "models": {"claude-opus-5-5": {"requests": 4, "input": 12, "output": 168, "cache_read": 120_384,
                       "cache_write_5m": 0, "cache_write_1h": 74_157, "thinking": 0, "web_search": 0, "web_fetch": 0}}})
        );
        // Before the resume: the first two prompts' three requests.
        let three: String = U1.lines().take(3).map(|line| format!("{line}\n")).collect();
        assert_eq!(sums_of(three.as_bytes()).requests, 3);
    }

    #[test]
    fn any_split_of_the_bytes_sums_the_same() {
        let all = U1.as_bytes();
        let whole = sums_of(all);
        for cut in 0..=all.len() {
            let mut scanner = Scanner::default();
            scanner.feed(&all[..cut]);
            scanner.feed(&all[cut..]);
            assert_eq!(scanner.sums(), whole, "cut at {cut}");
        }
    }

    #[test]
    fn a_request_on_three_lines_counts_once_with_its_newest_figures() {
        let bytes = response("r1", "m", 1, 1) + &response("r1", "m", 1, 5) + &response("r1", "m", 1, 9);
        let sums = sums_of(bytes.as_bytes());
        assert_eq!((sums.requests, sums.models["m"].output), (1, Some(9)));
        // Committed once another comes; still once.
        let sums = sums_of((bytes + &response("r2", "m", 2, 2)).as_bytes());
        assert_eq!((sums.requests, sums.models["m"].input, sums.models["m"].output), (2, Some(3), Some(11)));
    }

    #[test]
    fn a_repeated_id_after_others_is_skipped() {
        let bytes = response("r1", "m", 1, 1) + &response("r2", "m", 1, 1) + &response("r1", "m", 50, 50) + &response("r3", "m", 1, 1);
        let sums = sums_of(bytes.as_bytes());
        assert_eq!((sums.requests, sums.models["m"].input), (3, Some(3)));
        // Past the last `RECENT` ids, it would count again: the bound.
        let mut many: String = (0..=RECENT + 1).map(|n| response(&format!("x{n}"), "m", 0, 0)).collect();
        many += &response("x0", "m", 0, 0);
        many += &response("end", "m", 0, 0);
        assert_eq!(sums_of(many.as_bytes()).requests, RECENT as u64 + 4);
    }

    #[test]
    fn a_cut_last_line_counts_once_complete() {
        let line = response("r1", "m", 7, 1);
        let (head, tail) = line.split_at(line.len() - 10);
        let mut scanner = Scanner::default();
        scanner.feed(head.as_bytes());
        assert_eq!(scanner.records(), 0, "not yet");
        scanner.feed(tail.as_bytes());
        assert_eq!((scanner.records(), scanner.sums().models["m"].input), (1, Some(7)));
        let crlf = line.replace('\n', "\r\n");
        assert_eq!(sums_of(crlf.as_bytes()).requests, 1);
    }

    #[test]
    fn a_long_line_is_passed_over() {
        let long = format!(
            r#"{{"type":"assistant","requestId":"big","message":{{"model":"m","usage":{{"input_tokens":9}},"content":"{}"}}}}"#,
            "x".repeat(200 * 1024)
        );
        let bytes = format!("{}{long}\n{}", response("r1", "m", 1, 0), response("r2", "m", 2, 0));
        let sums = sums_of(bytes.as_bytes());
        assert_eq!((sums.requests, sums.models["m"].input), (2, Some(3)));
        let mut scanner = Scanner::default();
        for byte in bytes.as_bytes() {
            scanner.feed(std::slice::from_ref(byte));
            assert!(scanner.lines.pending() <= MAX_LINE);
        }
        assert_eq!(scanner.sums(), sums);
    }

    #[test]
    fn a_field_of_another_shape_is_odd_and_adds_nothing() {
        let odd = r#"{"requestId":"r1","timestamp":"t","message":{"model":"m","usage":{"input_tokens":"many","output_tokens":-1,"cache_creation":7}}}"#;
        let sums = sums_of(format!("{odd}\n").as_bytes());
        assert_eq!((sums.requests, sums.odd), (1, 1));
        assert_eq!(sums.models["m"], ModelSums { requests: 1, ..ModelSums::default() });
        // No model: summed under `other`, odd.
        let bare = r#"{"requestId":"r2","timestamp":"t","message":{"usage":{"input_tokens":4}}}"#;
        let sums = sums_of(format!("{bare}\n").as_bytes());
        assert_eq!((sums.models[OTHER].input, sums.odd), (Some(4), 1));
        // Without the split, the cache write is the five minutes'.
        let whole = r#"{"requestId":"r3","timestamp":"t","message":{"model":"m","usage":{"cache_creation_input_tokens":6}}}"#;
        let sums = sums_of(format!("{whole}\n").as_bytes());
        assert_eq!((sums.models["m"].cache_write_5m, sums.models["m"].cache_write_1h, sums.odd), (Some(6), None, 0));
    }

    #[test]
    fn other_lines_add_nothing() {
        for line in [
            r#"not json "requestId" "usage""#,
            r#"["requestId", "usage"]"#,
            r#"{"type":"user","message":{"content":"\"requestId\" \"usage\""}}"#,
            r#"{"requestId":7,"message":{"usage":{"input_tokens":1}}}"#,
            r#"{"requestId":"r","message":{"usage":5}}"#,
            r#"{"requestId":"r","usage":{"input_tokens":1}}"#,
            "\u{0}\u{ff}\"requestId\"\"usage\"",
        ] {
            assert_eq!(sums_of(format!("{line}\n").as_bytes()), Sums::default(), "{line}");
        }
        let bad_utf8 = [b"\xff\xfe\"requestId\"\"usage\"\n".as_slice(), response("r", "m", 4, 0).as_bytes()].concat();
        assert_eq!(sums_of(&bad_utf8).models["m"].input, Some(4));
        assert_eq!(sums_of(b"\n\n"), Sums::default());
    }

    #[test]
    fn at_most_eight_models_then_other() {
        let bytes: String = (0..12).map(|n| response(&format!("r{n}"), &format!("model-{n:02}"), 1, 0)).collect();
        let sums = sums_of(bytes.as_bytes());
        assert_eq!(sums.models.len(), MAX_MODELS + 1);
        assert_eq!((sums.models[OTHER].requests, sums.models[OTHER].input), (4, Some(4)));
        // A model kept apart stays apart past the bound.
        let again = bytes + &response("again", "model-00", 5, 0);
        assert_eq!(sums_of(again.as_bytes()).models["model-00"].input, Some(6));
        // A long name is odd and goes under `other`.
        let long = response("long", &"n".repeat(MAX_TEXT + 1), 1, 0);
        let sums = sums_of(long.as_bytes());
        assert_eq!((sums.models[OTHER].requests, sums.odd), (1, 1));
    }

    /// Nine models of every kind at its largest, with the longest names
    /// and time, stay within the reader's `MAX_FILES_ENTRY` (4 KiB).
    #[test]
    fn the_entry_is_bounded() {
        let full = ModelSums {
            requests: u64::MAX,
            input: Some(u64::MAX),
            output: Some(u64::MAX),
            cache_read: Some(u64::MAX),
            cache_write_5m: Some(u64::MAX),
            cache_write_1h: Some(u64::MAX),
            thinking: Some(u64::MAX),
            web_search: Some(u64::MAX),
            web_fetch: Some(u64::MAX),
        };
        let sums = Sums {
            requests: u64::MAX,
            models: (0..=MAX_MODELS).map(|n| (format!("{n}{}", "m".repeat(MAX_TEXT - 1)), full.clone())).collect(),
            timestamp: Some("t".repeat(MAX_TEXT)),
            odd: u64::MAX,
        };
        let bytes = serde_json::to_vec(&Value::Object(sums.entry())).expect("encoded");
        assert!(bytes.len() <= 4096, "{}", bytes.len());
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

    /// Random bytes spliced with U1's responses and noise never panic, and
    /// any three-way split sums as the whole does.
    #[test]
    fn no_bytes_make_the_scanner_panic_or_split_differently() {
        let mut rng = XorShift(0xc1a0_de5e_ed00_0001);
        let pieces: [&[u8]; 8] =
            [b"\n", b"\"requestId\"", b"\"usage\"", b"{", b"}", b"\r", U1.as_bytes(), b"\"input_tokens\":"];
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
            assert_eq!(scanner.sums(), whole);
        }
        let all = U1.as_bytes();
        for cut in 0..all.len() {
            let _ = sums_of(&all[cut..]);
        }
    }
}
