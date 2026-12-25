//! What Brindle's MCP server says to the core (OpenSpec change
//! `agents-mcp-server`, design decision 5).
//!
//! `brindle-remote mcp` is an agent's child, one for each agent session. For
//! each call of its tool it connects to the core's socket or pipe and
//! speaks this protocol there, not the client's: it can hand over the
//! files of one call, and nothing else.
//!
//! | type | name           | direction   | payload                  |
//! |-----:|----------------|-------------|--------------------------|
//! | 0xE0 | `TOOL_HELLO`   | tool → core | `min, max, token, build` |
//! | 0xE1 | `TOOL_WELCOME` | core → tool | `version`                |
//! | 0xE2 | `TOOL_SEND`    | tool → core | `call, files, caption?`  |
//! | 0xE3 | `TOOL_SENT`    | core → tool | `files`                  |
//!
//! `TOOL_HELLO` is the connection's first frame, in place of a client's
//! `HELLO`, and offers a range of versions as that does. The core answers
//! either request with the client protocol's `ERROR` instead when it
//! refuses. The types are a range of their own, so a core from before this
//! protocol refuses the first frame as an unknown message.
//!
//! **What comes in is an agent's.** Every bound is checked by the decoder,
//! so a message past one doesn't read. A message that doesn't read is told
//! by its name alone: serde's words quote what was wrong, which could be a
//! token or a path. A [`ToolToken`] prints as `[token]`, and a
//! [`ToolSend`] as its counts.

use std::fmt;
use std::io;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::Frame;
use crate::client::{ErrorMessage, MSG_ERROR};
use crate::version::VersionRange;
use crate::wire;

/// The tool protocol versions this build speaks.
pub const PROTOCOLS: VersionRange = VersionRange::new(1, 1);

pub const MSG_TOOL_HELLO: u8 = 0xE0;
pub const MSG_TOOL_WELCOME: u8 = 0xE1;
pub const MSG_TOOL_SEND: u8 = 0xE2;
pub const MSG_TOOL_SENT: u8 = 0xE3;

/// The most files one `TOOL_SEND` names, and the fewest is one
/// (`brindle_transcript::MAX_SENT_FILES`, which this crate can't name).
pub const MAX_SEND_FILES: usize = 20;

/// The longest path a `TOOL_SEND` names, in bytes
/// (`brindle_transcript::MAX_PATH`).
pub const MAX_SEND_PATH: usize = 4 * 1024;

/// The longest caption a `TOOL_SEND` carries, in bytes; the tool cuts a
/// longer one (`brindle_transcript::MAX_SENT_CAPTION`).
pub const MAX_SEND_CAPTION: usize = 4 * 1024;

/// The `ERROR` for a token that names no conversation, in answer to a
/// `TOOL_HELLO` or a `TOOL_SEND`. The tool passes it and [`BUSY`] on to its
/// agent word for word, and any other `ERROR` before a `TOOL_WELCOME` as
/// its own words: that one may be an older core's, which speaks of
/// messages the agent never heard of.
pub const OVER: &str = "Brindle no longer has this conversation";

/// The `ERROR` when a conversation already has as many tool connections as
/// it may.
pub const BUSY: &str = "Brindle is still taking this conversation's last files; try again later";

/// The longest build id a `TOOL_HELLO` names.
const MAX_BUILD: usize = 256;

/// Whether `msg_type` opens a tool's connection, which is then no client's.
pub const fn opens_a_tool(msg_type: u8) -> bool {
    msg_type == MSG_TOOL_HELLO
}

/// Names one start of one agent session: 128 random bits that the core
/// makes for each `session/new`, `session/load` and `session/resume` it
/// writes, as 32 hexadecimal digits on the wire.
///
/// It says which conversation a call belongs to, and is kept out of sight:
/// `Debug` prints `[token]`, there is no `Display`, and
/// [`ToolToken::reveal`] is the one way to its digits. Two compare in the
/// same time wherever they differ.
#[derive(Clone)]
pub struct ToolToken([u8; 16]);

impl ToolToken {
    /// The token of these random bytes, which the caller's shell made.
    pub fn new(random: [u8; 16]) -> Self {
        Self(random)
    }

    /// The token `digits` writes: 32 lower-case hexadecimal digits, and
    /// nothing else.
    pub fn parse(digits: &str) -> Option<Self> {
        let digits = digits.as_bytes();
        if digits.len() != 32 {
            return None;
        }
        let digit = |byte: u8| match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            _ => None,
        };
        let mut token = [0; 16];
        let (pairs, _) = digits.as_chunks::<2>();
        for (byte, [high, low]) in token.iter_mut().zip(pairs) {
            *byte = digit(*high)? << 4 | digit(*low)?;
        }
        Some(Self(token))
    }

    /// Its digits, for the environment of the program that is given it, the
    /// wire and the session's checkpoint. Never for a log or a message.
    pub fn reveal(&self) -> String {
        self.0.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

impl PartialEq for ToolToken {
    /// Every byte is compared whatever the ones before it were, so how long
    /// it takes says nothing of where they differ.
    fn eq(&self, other: &Self) -> bool {
        let differ = self.0.iter().zip(&other.0).fold(0, |differ, (a, b)| std::hint::black_box(differ | (a ^ b)));
        differ == 0
    }
}

impl Eq for ToolToken {}

impl fmt::Debug for ToolToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[token]")
    }
}

impl Serialize for ToolToken {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.reveal())
    }
}

impl<'de> Deserialize<'de> for ToolToken {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Nothing of what was given is in the error.
        let bad = || serde::de::Error::custom("not a token");
        let digits = String::deserialize(deserializer).map_err(|_| bad())?;
        Self::parse(&digits).ok_or_else(bad)
    }
}

/// `TOOL_HELLO`: a tool process that was started with `token`, offering
/// versions `min` to `max`. Alone on a connection it says that the process
/// is there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolHello {
    pub min: u32,
    pub max: u32,
    pub token: ToolToken,
    /// The tool process's build, for the core's log.
    #[serde(default, deserialize_with = "bounded_build")]
    pub build: String,
}

impl ToolHello {
    pub fn range(&self) -> VersionRange {
        VersionRange::new(self.min, self.max)
    }
}

/// A build id that can be logged: one past [`MAX_BUILD`], or that isn't
/// plain ASCII, reads as none.
fn bounded_build<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let build = String::deserialize(deserializer)?;
    let plain = build.len() <= MAX_BUILD && build.bytes().all(|byte| byte.is_ascii_graphic());
    Ok(if plain { build } else { String::new() })
}

/// `TOOL_WELCOME`: the negotiated version, which everything after uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolWelcome {
    pub version: u32,
}

/// Why files can't be a `TOOL_SEND`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadSend {
    /// None, or more than [`MAX_SEND_FILES`].
    FileCount { count: usize },
    /// A path over [`MAX_SEND_PATH`].
    LongPath { bytes: usize },
    /// A caption over [`MAX_SEND_CAPTION`].
    LongCaption { bytes: usize },
}

impl fmt::Display for BadSend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FileCount { count } => write!(f, "1 to {MAX_SEND_FILES} paths are taken, not {count}"),
            Self::LongPath { bytes } => write!(f, "a path is at most {MAX_SEND_PATH} bytes, not {bytes}"),
            Self::LongCaption { bytes } => write!(f, "a caption is at most {MAX_SEND_CAPTION} bytes, not {bytes}"),
        }
    }
}

impl std::error::Error for BadSend {}

/// `TOOL_SEND`: the files of one call, as the agent named them, within the
/// bounds. `call` is a random number the tool process made for it: the
/// same one again is the same call, whose answer was lost.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "SendForm")]
pub struct ToolSend {
    call: u64,
    files: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    caption: Option<String>,
}

#[derive(Deserialize)]
struct SendForm {
    call: u64,
    files: Vec<String>,
    #[serde(default)]
    caption: Option<String>,
}

impl TryFrom<SendForm> for ToolSend {
    type Error = BadSend;

    fn try_from(form: SendForm) -> Result<Self, BadSend> {
        Self::new(form.call, form.files, form.caption)
    }
}

impl ToolSend {
    pub fn new(call: u64, files: Vec<String>, caption: Option<String>) -> Result<Self, BadSend> {
        if files.is_empty() || files.len() > MAX_SEND_FILES {
            return Err(BadSend::FileCount { count: files.len() });
        }
        if let Some(long) = files.iter().find(|path| path.len() > MAX_SEND_PATH) {
            return Err(BadSend::LongPath { bytes: long.len() });
        }
        match &caption {
            Some(caption) if caption.len() > MAX_SEND_CAPTION => Err(BadSend::LongCaption { bytes: caption.len() }),
            Some(_) | None => Ok(Self { call, files, caption }),
        }
    }

    pub fn call(&self) -> u64 {
        self.call
    }

    /// The paths, in the agent's order; at least one.
    pub fn files(&self) -> &[String] {
        &self.files
    }

    pub fn caption(&self) -> Option<&str> {
        self.caption.as_deref()
    }
}

impl fmt::Debug for ToolSend {
    /// Its counts: the paths and the caption are the user's.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ToolSend")
            .field("call", &self.call)
            .field("files", &self.files.len())
            .field("caption", &self.caption.as_ref().map(String::len))
            .finish()
    }
}

/// What the agent is told of one file it sent. Not the reason the person
/// sees: a missing file, an unreadable one, one that isn't a regular file,
/// and one that a link led elsewhere for are all [`FileAnswer::NotFound`],
/// so none of them says which is true of a file the agent can't see.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileAnswer {
    Shown,
    NotFound,
    /// The path itself names another computer.
    Network,
    /// It wasn't looked at in time.
    TooSlow,
    /// The path itself holds a hidden or a control character, so it wasn't
    /// looked at. It says nothing of whether the file is there.
    Hidden,
    /// It is shown, but as a link and not as the picture it is (OpenSpec
    /// change `agents-sent-files`, decision 6): it is over 50 MiB.
    LinkTooLarge,
    /// As a link, since it is over 50 megapixels.
    LinkPixels,
    /// As a link, since its header doesn't say its dimensions.
    LinkNoSize,
    /// As a link, since the copies already kept leave no room for it.
    LinkNoRoom,
    /// As a link, since copying it took too long.
    LinkTooSlow,
    /// As a link, since it couldn't be copied.
    LinkFailed,
}

impl FileAnswer {
    /// Whether the user sees the file, as a picture or a link.
    pub fn is_shown(self) -> bool {
        match self {
            Self::Shown
            | Self::LinkTooLarge
            | Self::LinkPixels
            | Self::LinkNoSize
            | Self::LinkNoRoom
            | Self::LinkTooSlow
            | Self::LinkFailed => true,
            Self::NotFound | Self::Network | Self::TooSlow | Self::Hidden => false,
        }
    }
}

/// `TOOL_SENT`: what became of each file of a `TOOL_SEND`, in its order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "SentForm")]
pub struct ToolSent {
    files: Vec<FileAnswer>,
}

#[derive(Deserialize)]
struct SentForm {
    files: Vec<FileAnswer>,
}

impl TryFrom<SentForm> for ToolSent {
    type Error = BadSend;

    fn try_from(form: SentForm) -> Result<Self, BadSend> {
        Self::new(form.files)
    }
}

impl ToolSent {
    pub fn new(files: Vec<FileAnswer>) -> Result<Self, BadSend> {
        if files.is_empty() || files.len() > MAX_SEND_FILES {
            return Err(BadSend::FileCount { count: files.len() });
        }
        Ok(Self { files })
    }

    pub fn files(&self) -> &[FileAnswer] {
        &self.files
    }
}

/// What a tool process says to the core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolToCore {
    Hello(ToolHello),
    Send(ToolSend),
}

impl ToolToCore {
    pub fn encode(&self) -> io::Result<Frame> {
        match self {
            Self::Hello(m) => wire::json(MSG_TOOL_HELLO, m),
            Self::Send(m) => wire::json(MSG_TOOL_SEND, m),
        }
    }

    pub fn decode(frame: &Frame) -> io::Result<Self> {
        Ok(match frame.msg_type {
            MSG_TOOL_HELLO => Self::Hello(read("TOOL_HELLO", frame)?),
            MSG_TOOL_SEND => Self::Send(read("TOOL_SEND", frame)?),
            other => return Err(wire::unknown_type("tool", other)),
        })
    }
}

/// What the core says to a tool process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreToTool {
    Welcome(ToolWelcome),
    Sent(ToolSent),
    /// The request is refused, in words for the agent: the client
    /// protocol's `ERROR`, naming neither a request nor a session.
    Error(ErrorMessage),
}

impl CoreToTool {
    /// An `ERROR` saying `message`.
    pub fn error(message: impl Into<String>) -> Self {
        Self::Error(ErrorMessage {
            req: None,
            session: None,
            message: message.into(),
            picture: None,
        })
    }

    pub fn encode(&self) -> io::Result<Frame> {
        match self {
            Self::Welcome(m) => wire::json(MSG_TOOL_WELCOME, m),
            Self::Sent(m) => wire::json(MSG_TOOL_SENT, m),
            Self::Error(m) => wire::json(MSG_ERROR, m),
        }
    }

    pub fn decode(frame: &Frame) -> io::Result<Self> {
        Ok(match frame.msg_type {
            MSG_TOOL_WELCOME => Self::Welcome(read("TOOL_WELCOME", frame)?),
            MSG_TOOL_SENT => Self::Sent(read("TOOL_SENT", frame)?),
            MSG_ERROR => Self::Error(read("ERROR", frame)?),
            other => return Err(wire::unknown_type("core-to-tool", other)),
        })
    }
}

/// `frame` as the message `name`; one that doesn't read is told by its name
/// alone, never by serde's words, which quote what was given.
fn read<T: serde::de::DeserializeOwned>(name: &str, frame: &Frame) -> io::Result<T> {
    serde_json::from_slice(&frame.payload).map_err(|_| wire::invalid(format!("bad {name}")))
}

#[cfg(test)]
pub(crate) mod samples {
    use super::*;

    pub fn token() -> ToolToken {
        ToolToken::new(*b"\x00\x11\x22\x33\x44\x55\x66\x77\x88\x99\xaa\xbb\xcc\xdd\xee\xff")
    }

    pub fn to_core() -> Vec<ToolToCore> {
        vec![
            ToolToCore::Hello(ToolHello { min: 1, max: 1, token: token(), build: "e4a3".into() }),
            ToolToCore::Hello(ToolHello { min: 1, max: 3, token: token(), build: String::new() }),
            ToolToCore::Send(ToolSend::new(u64::MAX, vec!["/p/a.png".into(), "~/b \"c\".pdf".into()], None).unwrap()),
            ToolToCore::Send(ToolSend::new(7, vec!["C:\\p\\é.png".into()], Some("Before\nand after".into())).unwrap()),
        ]
    }

    pub fn to_tool() -> Vec<CoreToTool> {
        vec![
            CoreToTool::Welcome(ToolWelcome { version: 1 }),
            CoreToTool::Sent(
                ToolSent::new(vec![
                    FileAnswer::Shown,
                    FileAnswer::NotFound,
                    FileAnswer::Network,
                    FileAnswer::TooSlow,
                    FileAnswer::Hidden,
                ])
                .unwrap(),
            ),
            CoreToTool::error("Brindle no longer has this conversation"),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::samples::*;
    use super::*;
    use crate::{client, holder, relay};

    #[test]
    fn every_tool_message_round_trips_on_types_no_other_protocol_reads() {
        for message in to_core() {
            let frame = message.encode().unwrap();
            assert_eq!(ToolToCore::decode(&frame).unwrap(), message);
            assert!(client::ToCore::decode(&frame).is_err(), "a client's decoder refuses it");
            assert!(CoreToTool::decode(&frame).is_err() && holder::ToCore::decode(&frame).is_err());
            assert!(!relay::is_relay_type(frame.msg_type));
            assert_eq!(opens_a_tool(frame.msg_type), matches!(message, ToolToCore::Hello(_)));
        }
        for message in to_tool() {
            let frame = message.encode().unwrap();
            assert_eq!(CoreToTool::decode(&frame).unwrap(), message);
            assert!(ToolToCore::decode(&frame).is_err());
        }
        assert!(!opens_a_tool(client::MSG_HELLO));
    }

    /// A tool's connection can't say what a client says: each of a client's
    /// messages is an unknown type here.
    #[test]
    fn a_clients_messages_dont_read_on_a_tools_connection() {
        for message in client::samples::to_core() {
            let frame = message.encode().unwrap();
            assert!(ToolToCore::decode(&frame).is_err(), "{}", frame.msg_type);
        }
    }

    #[test]
    fn a_token_is_32_lower_case_hexadecimal_digits() {
        let token = token();
        assert_eq!(token.reveal(), "00112233445566778899aabbccddeeff");
        assert_eq!(ToolToken::parse(&token.reveal()), Some(token));
        for bad in [
            "",
            "00112233445566778899aabbccddeef",
            "00112233445566778899aabbccddeeff0",
            "00112233445566778899AABBCCDDEEFF",
            "0011223344556677 899aabbccddeeff",
            "00112233445566778899aabbccddeeg0",
            "+0112233445566778899aabbccddeeff",
            "éé112233445566778899aabbccddee",
        ] {
            assert_eq!(ToolToken::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn tokens_are_equal_only_when_every_byte_is() {
        let token = token();
        assert_eq!(token, token.clone());
        for at in 0..16 {
            for bit in [0x01, 0x80] {
                let mut other = token.clone();
                other.0[at] ^= bit;
                assert_ne!(other, token, "byte {at}");
            }
        }
    }

    /// Task 2.3: neither a debug form nor an error holds a token, a path or
    /// a caption.
    #[test]
    fn no_debug_form_and_no_error_holds_a_token_or_a_path() {
        let token = token();
        assert_eq!(format!("{token:?}"), "[token]");
        let digits = token.reveal();
        let hidden = |text: &str| {
            for secret in [digits.as_str(), &digits[..8], "a.png", "/p/", "Before"] {
                assert!(!text.contains(secret), "{text}");
            }
        };
        for message in to_core() {
            hidden(&format!("{message:?}"));
            hidden(&format!("{message:#?}"));
        }
        // Each payload is wrong where a decoder's words would quote it.
        let bad = [
            (MSG_TOOL_HELLO, format!(r#"{{"min":"{digits}","max":1,"token":"{digits}"}}"#)),
            (MSG_TOOL_HELLO, format!(r#"{{"min":1,"max":1,"token":"{digits}0"}}"#)),
            (MSG_TOOL_HELLO, format!(r#"{{"min":1,"max":1,"token":["{digits}"]}}"#)),
            (MSG_TOOL_HELLO, format!(r#""{digits}""#)),
            (MSG_TOOL_SEND, r#"{"call":"/p/a.png","files":["/p/a.png"]}"#.to_owned()),
            (MSG_TOOL_SEND, r#"{"call":1,"files":"/p/a.png"}"#.to_owned()),
            (MSG_TOOL_SEND, r#"{"call":1,"files":[],"caption":"Before"}"#.to_owned()),
        ];
        for (msg_type, payload) in bad {
            let error = ToolToCore::decode(&Frame::new(msg_type, payload.into_bytes()).unwrap()).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            hidden(&error.to_string());
            hidden(&format!("{error:?}"));
        }
    }

    #[test]
    fn a_send_is_read_only_within_its_bounds() {
        let send = |files: usize, path: usize, caption: usize| {
            ToolSend::new(1, vec!["p".repeat(path); files], Some("c".repeat(caption)))
        };
        let largest = send(MAX_SEND_FILES, MAX_SEND_PATH, MAX_SEND_CAPTION).unwrap();
        assert_eq!(send(0, 1, 0), Err(BadSend::FileCount { count: 0 }));
        assert_eq!(send(21, 1, 0), Err(BadSend::FileCount { count: 21 }));
        assert_eq!(send(1, MAX_SEND_PATH + 1, 0), Err(BadSend::LongPath { bytes: MAX_SEND_PATH + 1 }));
        assert_eq!(send(1, 1, MAX_SEND_CAPTION + 1), Err(BadSend::LongCaption { bytes: MAX_SEND_CAPTION + 1 }));
        assert_eq!(BadSend::FileCount { count: 21 }.to_string(), "1 to 20 paths are taken, not 21");
        let frame = ToolToCore::Send(largest).encode().unwrap();
        assert!(ToolToCore::decode(&frame).is_ok());
        // The wire holds the bounds too, and every path of controls still
        // fits a frame.
        for payload in [
            serde_json::json!({"call": 1, "files": []}),
            serde_json::json!({"call": 1, "files": vec!["p"; MAX_SEND_FILES + 1]}),
            serde_json::json!({"call": 1, "files": ["p".repeat(MAX_SEND_PATH + 1)]}),
            serde_json::json!({"call": 1, "files": ["p"], "caption": "c".repeat(MAX_SEND_CAPTION + 1)}),
            serde_json::json!({"call": -1, "files": ["p"]}),
            serde_json::json!({"files": ["p"]}),
        ] {
            let frame = Frame::json(MSG_TOOL_SEND, &payload).unwrap();
            assert!(ToolToCore::decode(&frame).is_err());
        }
        let controls = vec!["\u{1}".repeat(MAX_SEND_PATH); MAX_SEND_FILES];
        assert!(ToolToCore::Send(ToolSend::new(1, controls, None).unwrap()).encode().is_ok());
        for files in [Vec::new(), vec![FileAnswer::Shown; MAX_SEND_FILES + 1]] {
            let frame = Frame::json(MSG_TOOL_SENT, &serde_json::json!({"files": files})).unwrap();
            assert!(CoreToTool::decode(&frame).is_err());
        }
    }

    /// Fields a later version adds are ignored, an older hello without its
    /// build reads, and a build that can't be logged is none.
    #[test]
    fn a_hello_reads_across_builds() {
        let hello = |more: &str| {
            let payload = format!(r#"{{"min":1,"max":2,"token":"{}"{more}}}"#, token().reveal());
            match ToolToCore::decode(&Frame::new(MSG_TOOL_HELLO, payload.into_bytes()).unwrap()).unwrap() {
                ToolToCore::Hello(hello) => hello,
                ToolToCore::Send(_) => panic!("not a hello"),
            }
        };
        assert_eq!(hello("").range(), VersionRange::new(1, 2));
        assert_eq!(hello(r#","build":"e4a3","later":{"x":[1]}"#).build, "e4a3");
        assert_eq!(hello(r#","build":"a\nb""#).build, "");
        assert_eq!(hello(&format!(r#","build":"{}""#, "b".repeat(MAX_BUILD + 1))).build, "");
    }
}
