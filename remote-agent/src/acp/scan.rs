//! The top level of a line too long to keep (OpenSpec change
//! `agents-bounds-no-silent-loss`, design decision 1): [`Scan`] reads a line
//! past `MAX_LINE` byte by byte as `Lines` drops it, and keeps only what it
//! needs to find the line's top-level `id` and `method`, wherever they sit
//! (one real agent, Antigravity, writes a request's `id` after its
//! `params`). At the line's end [`Scan::finish`] says what it found as a
//! [`Head`], so a request is answered and an answer settles its request
//! though the line itself is gone.
//!
//! The state is bounded: the nesting depth (saturating, since only the top
//! level matters), whether it is inside a string and after a backslash,
//! the key being read (at most 8 bytes, or "other"), and the raw JSON of
//! the top-level `id`, `method`, and `jsonrpc` values, each within its
//! bound ([`MAX_ID_LEN`], [`MAX_METHOD`], 8 bytes). Anything it can't read
//! (not an object, a key or value past its bound, an `id` or `method`
//! given twice, an `id` that isn't a number or string, no `"jsonrpc":
//! "2.0"`) gives up, and the line is [`Head::Unknown`]. It never panics on
//! any byte (`railway R5`).
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use brindle_remote_protocol::serde_json::{self, Value};

use super::envelope::{Id, MAX_ID_LEN};

/// The longest top-level `method` a scan keeps, as raw JSON with its
/// quotes: a longer one gives up.
pub const MAX_METHOD: usize = 256;

/// The longest key a scan tells apart: `jsonrpc` is the longest it needs.
pub const MAX_KEY: usize = 8;

/// The longest `jsonrpc` value a scan keeps, as raw JSON: `"2.0"` is 5.
pub const MAX_VERSION: usize = 8;

/// What a scanned line was, from its top level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Head {
    /// A top-level `method` and a readable `id`: a request.
    Request { id: Id, method: String },
    /// A readable `id` and no `method`: a response or an error.
    Answer { id: Id },
    /// A `method` and no `id`: a notification.
    Notification { method: String },
    /// Anything else: not an object, no `"jsonrpc": "2.0"`, a repeated or
    /// unreadable `id` or `method`, or a key the scan can't read.
    Unknown,
}

/// Where a scan stands inside or outside a JSON string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Text {
    /// Outside every string.
    Out,
    /// Inside a string.
    In,
    /// Inside a string, just after a backslash.
    Escaped,
}

/// Where a scan stands in the top-level object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// Before the object's `{`.
    Start,
    /// In the object, before a key (or inside one, while [`Text::In`]).
    Key,
    /// After a key, before its `:`.
    Colon,
    /// After a `:`, before the value.
    Value,
    /// Inside a top-level value.
    InValue,
    /// After a value, before a `,` or the `}`.
    Comma,
    /// After the object's `}`.
    End,
}

/// Which top-level field a value belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Id,
    Method,
    Jsonrpc,
    Other,
}

impl Field {
    /// The most raw bytes of this field's value kept, if it is kept.
    fn bound(self) -> Option<usize> {
        match self {
            Self::Id => Some(MAX_ID_LEN),
            Self::Method => Some(MAX_METHOD),
            Self::Jsonrpc => Some(MAX_VERSION),
            Self::Other => None,
        }
    }

    fn of(key: Option<&[u8]>) -> Self {
        match key {
            Some(b"id") => Self::Id,
            Some(b"method") => Self::Method,
            Some(b"jsonrpc") => Self::Jsonrpc,
            Some(_) | None => Self::Other,
        }
    }
}

/// A scan's whole state, for a checkpoint to write and read back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanParts {
    pub depth: u32,
    pub text: Text,
    pub at: At,
    /// The key being read: its bytes so far, `None` once it holds an
    /// escape or passes [`MAX_KEY`].
    pub key: Option<Vec<u8>>,
    /// The field whose value is next or being read.
    pub field: Field,
    /// The raw JSON of the top-level `id`, `method`, and `jsonrpc` values
    /// read so far (empty when none was).
    pub id: Vec<u8>,
    pub method: Vec<u8>,
    pub jsonrpc: Vec<u8>,
    /// Whether the scan gave up: the line is [`Head::Unknown`].
    pub gave_up: bool,
}

/// The bounded scan of one line's top level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan(ScanParts);

impl Default for Scan {
    fn default() -> Self {
        Self::new()
    }
}

impl Scan {
    /// Before the line's first byte.
    pub fn new() -> Self {
        Self(ScanParts {
            depth: 0,
            text: Text::Out,
            at: At::Start,
            key: None,
            field: Field::Other,
            id: Vec::new(),
            method: Vec::new(),
            jsonrpc: Vec::new(),
            gave_up: false,
        })
    }

    /// A scan of `bytes` from the line's start.
    pub fn of(bytes: &[u8]) -> Self {
        let mut scan = Self::new();
        scan.feed(bytes);
        scan
    }

    /// The scan's state.
    pub fn parts(&self) -> &ScanParts {
        &self.0
    }

    /// A scan as a checkpoint left it, when its captures are within their
    /// bounds.
    pub fn from_parts(parts: ScanParts) -> Option<Self> {
        let within = parts.key.as_ref().is_none_or(|key| key.len() <= MAX_KEY)
            && parts.id.len() <= MAX_ID_LEN
            && parts.method.len() <= MAX_METHOD
            && parts.jsonrpc.len() <= MAX_VERSION;
        within.then_some(Self(parts))
    }

    /// Reads the line's next bytes.
    pub fn feed(&mut self, bytes: &[u8]) {
        for byte in bytes {
            if self.0.gave_up {
                return;
            }
            self.byte(*byte);
        }
    }

    /// What the line was, once it ended.
    pub fn finish(&self) -> Head {
        let s = &self.0;
        if s.gave_up || s.at != At::End || s.jsonrpc.is_empty() {
            return Head::Unknown;
        }
        let id = (!s.id.is_empty()).then(|| read_id(&s.id));
        let method = (!s.method.is_empty()).then(|| read_method(&s.method));
        match (id, method) {
            (Some(Some(id)), Some(Some(method))) => Head::Request { id, method },
            (Some(Some(id)), None) => Head::Answer { id },
            (None, Some(Some(method))) => Head::Notification { method },
            (Some(None), _) | (_, Some(None)) | (None, None) => Head::Unknown,
        }
    }

    fn give_up(&mut self) {
        self.0.gave_up = true;
    }

    fn byte(&mut self, byte: u8) {
        match self.0.text {
            Text::Escaped => {
                self.0.text = Text::In;
                self.in_string(byte, true);
            }
            Text::In => match byte {
                b'\\' => {
                    self.0.text = Text::Escaped;
                    self.in_string(byte, true);
                }
                b'"' => {
                    self.0.text = Text::Out;
                    self.string_ended();
                }
                _ => self.in_string(byte, false),
            },
            Text::Out => self.outside(byte),
        }
    }

    /// A byte inside a string; `escape` for a backslash or the byte after
    /// one.
    fn in_string(&mut self, byte: u8, escape: bool) {
        if self.0.depth != 1 {
            return;
        }
        match self.0.at {
            At::Key => {
                let key = self.0.key.take().filter(|key| !escape && key.len() < MAX_KEY);
                self.0.key = key.map(|mut key| {
                    key.push(byte);
                    key
                });
            }
            At::InValue => self.capture(byte),
            At::Start | At::Colon | At::Value | At::Comma | At::End => {}
        }
    }

    /// A string's closing quote.
    fn string_ended(&mut self) {
        if self.0.depth != 1 {
            return;
        }
        match self.0.at {
            At::Key => {
                let field = Field::of(self.0.key.take().as_deref());
                let repeated = match field {
                    Field::Id => !self.0.id.is_empty(),
                    Field::Method => !self.0.method.is_empty(),
                    Field::Jsonrpc => !self.0.jsonrpc.is_empty(),
                    Field::Other => false,
                };
                if repeated {
                    return self.give_up();
                }
                self.0.field = field;
                self.0.at = At::Colon;
            }
            At::InValue => {
                self.capture(b'"');
                self.value_ended();
            }
            At::Start | At::Colon | At::Value | At::Comma | At::End => {}
        }
    }

    /// A byte outside every string.
    fn outside(&mut self, byte: u8) {
        let space = matches!(byte, b' ' | b'\t' | b'\n' | b'\r');
        match self.0.depth {
            0 if space => {}
            0 => match self.0.at {
                At::Start => match byte {
                    b'{' => {
                        self.0.depth = 1;
                        self.0.at = At::Key;
                    }
                    _ => self.give_up(),
                },
                At::Key | At::Colon | At::Value | At::InValue | At::Comma | At::End => self.give_up(),
            },
            1 => self.top_level(byte, space),
            _ => match byte {
                b'"' => self.0.text = Text::In,
                b'{' | b'[' => self.0.depth = self.0.depth.saturating_add(1),
                b'}' | b']' => {
                    self.0.depth -= 1;
                    if self.0.depth == 1 {
                        self.0.at = At::Comma;
                    }
                }
                _ => {}
            },
        }
    }

    /// A byte outside every string, in the top-level object.
    fn top_level(&mut self, byte: u8, space: bool) {
        match self.0.at {
            At::Key => match byte {
                _ if space => {}
                b'"' => {
                    self.0.text = Text::In;
                    self.0.key = Some(Vec::new());
                }
                b'}' => self.close(),
                _ => self.give_up(),
            },
            At::Colon => match byte {
                _ if space => {}
                b':' => self.0.at = At::Value,
                _ => self.give_up(),
            },
            At::Value => match byte {
                _ if space => {}
                b'"' => {
                    self.0.text = Text::In;
                    self.0.at = At::InValue;
                    self.capture(byte);
                }
                b'{' | b'[' => {
                    if self.0.field.bound().is_some() {
                        return self.give_up();
                    }
                    self.0.depth = 2;
                    self.0.at = At::InValue;
                }
                b'}' | b']' | b',' | b':' => self.give_up(),
                _ => {
                    self.0.at = At::InValue;
                    self.capture(byte);
                }
            },
            // A scalar: strings and nested values end themselves.
            At::InValue => match byte {
                _ if space => self.value_ended(),
                b',' => {
                    self.value_ended();
                    self.0.at = At::Key;
                }
                b'}' => {
                    self.value_ended();
                    self.close();
                }
                b'{' | b'[' | b'"' | b':' | b']' => self.give_up(),
                _ => self.capture(byte),
            },
            At::Comma => match byte {
                _ if space => {}
                b',' => self.0.at = At::Key,
                b'}' => self.close(),
                _ => self.give_up(),
            },
            At::Start | At::End => self.give_up(),
        }
    }

    /// The top-level object's `}`.
    fn close(&mut self) {
        self.0.depth = 0;
        self.0.at = At::End;
    }

    /// Keeps a byte of the value being read, when its field is kept.
    fn capture(&mut self, byte: u8) {
        let Some(bound) = self.0.field.bound() else {
            return;
        };
        let held = match self.0.field {
            Field::Id => &mut self.0.id,
            Field::Method => &mut self.0.method,
            Field::Jsonrpc => &mut self.0.jsonrpc,
            Field::Other => return,
        };
        if held.len() >= bound {
            return self.give_up();
        }
        held.push(byte);
    }

    /// The value being read ended: a kept one must read as its field's.
    fn value_ended(&mut self) {
        let readable = match self.0.field {
            Field::Id => read_id(&self.0.id).is_some(),
            Field::Method => read_method(&self.0.method).is_some(),
            Field::Jsonrpc => parse(&self.0.jsonrpc).as_ref().and_then(Value::as_str) == Some("2.0"),
            Field::Other => true,
        };
        if !readable {
            return self.give_up();
        }
        self.0.field = Field::Other;
        self.0.at = At::Comma;
    }
}

/// Raw JSON as a value, invalid UTF-8 replaced first as `envelope::decode`
/// does.
fn parse(raw: &[u8]) -> Option<Value> {
    serde_json::from_str(&String::from_utf8_lossy(raw)).ok()
}

fn read_id(raw: &[u8]) -> Option<Id> {
    Id::parse(&parse(raw)?)
}

fn read_method(raw: &[u8]) -> Option<String> {
    match parse(raw)? {
        Value::String(method) => Some(method),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use brindle_remote_protocol::serde_json::json;

    fn head(line: &str) -> Head {
        Scan::of(line.as_bytes()).finish()
    }

    fn request(id: Value, method: &str) -> Head {
        Head::Request {
            id: Id::parse(&id).unwrap_or_else(|| panic!("not an id")),
            method: method.into(),
        }
    }

    fn answer(id: Value) -> Head {
        Head::Answer {
            id: Id::parse(&id).unwrap_or_else(|| panic!("not an id")),
        }
    }

    /// A line of `size` bytes of params between the fields.
    fn padded(before: &str, after: &str, size: usize) -> String {
        format!("{before}\"params\":{{\"content\":\"{}\"}}{after}", "x".repeat(size))
    }

    #[test]
    fn an_id_before_the_params_is_found() {
        let line = padded(
            r#"{"jsonrpc":"2.0","id":7,"method":"session/request_permission","#,
            "}",
            10_000,
        );
        assert_eq!(head(&line), request(json!(7), "session/request_permission"));
    }

    #[test]
    fn an_id_after_the_params_is_found_as_antigravity_writes_it() {
        let line = padded(
            r#"{"jsonrpc":"2.0","method":"session/request_permission","#,
            r#","id":"1"}"#,
            10_000,
        );
        assert_eq!(head(&line), request(json!("1"), "session/request_permission"));
    }

    #[test]
    fn a_response_with_its_result_before_its_id_is_an_answer() {
        let line = format!(r#"{{"jsonrpc":"2.0","result":{{"t":"{}"}},"id":3}}"#, "y".repeat(5_000));
        assert_eq!(head(&line), answer(json!(3)));
        assert_eq!(head(r#"{"id":4,"jsonrpc":"2.0","error":{"code":1,"message":"m"}}"#), answer(json!(4)));
    }

    #[test]
    fn a_notification_has_a_method_and_no_id() {
        assert_eq!(
            head(r#"{"jsonrpc":"2.0","method":"session/update","params":{"a":[1,2,{"b":"}"}]}}"#),
            Head::Notification {
                method: "session/update".into()
            }
        );
    }

    #[test]
    fn an_id_and_a_method_inside_the_params_are_ignored() {
        assert_eq!(
            head(r#"{"jsonrpc":"2.0","params":{"id":9,"method":"m","x":[{"id":1}]},"id":2}"#),
            answer(json!(2))
        );
        assert_eq!(head(r#"{"jsonrpc":"2.0","params":{"id":9,"method":"m"}}"#), Head::Unknown);
    }

    #[test]
    fn a_repeated_id_or_method_is_unknown() {
        assert_eq!(head(r#"{"jsonrpc":"2.0","id":1,"method":"m","id":2}"#), Head::Unknown);
        assert_eq!(head(r#"{"jsonrpc":"2.0","id":1,"method":"m","method":"n"}"#), Head::Unknown);
    }

    #[test]
    fn an_escaped_key_is_another_key() {
        assert_eq!(head(r#"{"jsonrpc":"2.0","\u0069d":1,"method":"m"}"#), Head::Notification { method: "m".into() });
        assert_eq!(head(r#"{"jsonrpc":"2.0","i\"d":1,"id":2}"#), answer(json!(2)));
    }

    #[test]
    fn a_string_holding_an_id_key_is_text() {
        assert_eq!(
            head(r#"{"jsonrpc":"2.0","params":"\"id\":5,\"method\":\"x\"","method":"m"}"#),
            Head::Notification { method: "m".into() }
        );
        assert_eq!(head(r#"{"jsonrpc":"2.0","params":"\\","id":"a\"b"}"#), answer(json!("a\"b")));
    }

    #[test]
    fn every_split_of_a_line_into_two_feeds_gives_the_same_head() {
        for line in [
            r#"{"jsonrpc":"2.0","method":"session/request_permission","params":{"t":"\\\"id\":1"},"id":"q\\\"1"}"#,
            r#"{ "id" : 12 , "jsonrpc" : "2.0" , "result" : { "a" : "\\" } }"#,
            r#"{"jsonrpc":"2.0","method":"m","params":["]","}","\""]}"#,
        ] {
            let whole = head(line);
            assert_ne!(whole, Head::Unknown, "{line}");
            for cut in 0..=line.len() {
                let mut scan = Scan::new();
                scan.feed(&line.as_bytes()[..cut]);
                scan.feed(&line.as_bytes()[cut..]);
                assert_eq!(scan.finish(), whole, "{line} cut at {cut}");
            }
        }
    }

    #[test]
    fn a_line_without_jsonrpc_2_is_unknown() {
        assert_eq!(head(r#"{"id":1,"method":"m"}"#), Head::Unknown);
        assert_eq!(head(r#"{"jsonrpc":"1.0","id":1,"method":"m"}"#), Head::Unknown);
        assert_eq!(head(r#"{"jsonrpc":2,"id":1,"method":"m"}"#), Head::Unknown);
    }

    #[test]
    fn a_line_that_is_not_an_object_is_unknown() {
        for line in ["[1]", "\"x\"", "12", "null", "", "  ", "{\"jsonrpc\":\"2.0\",\"id\":1", "{\"jsonrpc\":\"2.0\",\"id\":1}x"] {
            assert_eq!(head(line), Head::Unknown, "{line}");
        }
    }

    #[test]
    fn an_id_past_its_bound_or_unreadable_is_unknown() {
        let at = format!(r#"{{"jsonrpc":"2.0","id":"{}","method":"m"}}"#, "a".repeat(MAX_ID_LEN - 2));
        assert!(matches!(head(&at), Head::Request { .. }));
        let over = format!(r#"{{"jsonrpc":"2.0","id":"{}","method":"m"}}"#, "a".repeat(MAX_ID_LEN - 1));
        assert_eq!(head(&over), Head::Unknown);
        for id in ["null", "true", "{}", "[1]"] {
            assert_eq!(head(&format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"m"}}"#)), Head::Unknown, "{id}");
        }
    }

    #[test]
    fn a_method_past_its_bound_or_not_a_string_is_unknown() {
        let at = format!(r#"{{"jsonrpc":"2.0","id":1,"method":"{}"}}"#, "m".repeat(MAX_METHOD - 2));
        assert!(matches!(head(&at), Head::Request { .. }));
        let over = format!(r#"{{"jsonrpc":"2.0","id":1,"method":"{}"}}"#, "m".repeat(MAX_METHOD - 1));
        assert_eq!(head(&over), Head::Unknown);
        assert_eq!(head(r#"{"jsonrpc":"2.0","id":1,"method":7}"#), Head::Unknown);
    }

    #[test]
    fn a_scan_round_trips_through_its_parts() {
        let line = br#"{"jsonrpc":"2.0","id":"abc","method":"m"#;
        for cut in 0..=line.len() {
            let scan = Scan::of(&line[..cut]);
            let mut restored = Scan::from_parts(scan.parts().clone()).unwrap_or_else(|| panic!("in bounds"));
            assert_eq!(restored, scan);
            restored.feed(&line[cut..]);
            restored.feed(br#"","params":{}}"#);
            assert_eq!(restored.finish(), request(json!("abc"), "m"));
        }
        let mut parts = Scan::new().parts().clone();
        parts.method = vec![b'x'; MAX_METHOD + 1];
        assert_eq!(Scan::from_parts(parts), None);
    }

    // --- fuzz (`railway R5`), beside the envelope's -----------------------

    /// A fixed-seed xorshift, so the fuzz run is the same every time.
    struct XorShift(u64);

    impl XorShift {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n.max(1) as u64) as usize
        }
    }

    /// Captures with requests and answers of every captured agent, the
    /// id-last Antigravity ones among them.
    const CAPTURES: [&[u8]; 4] = [
        include_bytes!("../../tests/fixtures/acp/antigravity-1.5.16-edit-run.log"),
        include_bytes!("../../tests/fixtures/acp/antigravity-1.5.16-reject.log"),
        include_bytes!("../../tests/fixtures/acp/claude-agent-acp-0.112.0-edit-run.log"),
        include_bytes!("../../tests/fixtures/acp/claude-agent-acp-0.112.0-haiku-reject.log"),
    ];

    /// A capture's lines, without their direction.
    fn lines() -> Vec<&'static [u8]> {
        CAPTURES
            .iter()
            .flat_map(|bytes| bytes.split(|b| *b == b'\n'))
            .filter_map(|line| line.iter().position(|b| *b == b'\t').map(|tab| &line[tab + 1..]))
            .filter(|line| !line.is_empty())
            .collect()
    }

    #[test]
    fn every_captured_line_scans_to_its_envelopes_id_and_method() {
        use super::super::envelope::{Message, decode};
        let mut found = 0;
        for line in lines() {
            let want = match decode(line) {
                Ok(Message::Request { id, method, .. }) => Head::Request { id, method },
                Ok(Message::Notification { method, .. }) => Head::Notification { method },
                Ok(Message::Response { id, .. } | Message::Error { id: Some(id), .. }) => Head::Answer { id },
                Ok(Message::Error { id: None, .. }) | Err(_) => continue,
            };
            assert_eq!(Scan::of(line).finish(), want, "{}", String::from_utf8_lossy(line));
            found += 1;
        }
        assert!(found > 100, "{found}");
    }

    #[test]
    fn mutated_lines_split_anywhere_never_panic_and_scan_as_one_feed() {
        let mut rng = XorShift(0x9e37_79b9_7f4a_7c15);
        let seeds = lines();
        let alphabet = b"{}[]\":,0123456789-.eE \\ntrufalsjoicdm\xff\xc3";
        for _ in 0..5_000 {
            let mut line = seeds[rng.below(seeds.len())].to_vec();
            for _ in 0..=rng.below(4) {
                let at = rng.below(line.len() + 1);
                match rng.below(3) {
                    0 if at < line.len() => {
                        line.remove(at);
                    }
                    1 => line.insert(at, alphabet[rng.below(alphabet.len())]),
                    _ => line.truncate(at),
                }
            }
            let whole = Scan::of(&line).finish();
            let mut scan = Scan::new();
            let mut rest = line.as_slice();
            while !rest.is_empty() {
                let (chunk, tail) = rest.split_at(1 + rng.below(rest.len()));
                scan.feed(chunk);
                let parts = scan.parts();
                assert!(parts.id.len() <= MAX_ID_LEN && parts.method.len() <= MAX_METHOD);
                rest = tail;
            }
            assert_eq!(scan.finish(), whole, "{}", String::from_utf8_lossy(&line));
        }
    }
}
